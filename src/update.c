// Mem Reduct Fast: query GitHub without downloading, authenticating or installing.
#include "routine.h"
#include "rapp.h"
#include "resource.h"
#include "app.h"
#include "update.h"
#include "update_version.h"
#include <process.h>

#define UPDATE_POLL_MS 150U
#define UPDATE_UI_TIMEOUT_MS 12000ULL

// UI-owned state. The worker receives no HWND, heap payload or UI-owned pointer.
static HANDLE update_thread;
static ULONGLONG update_deadline;
static BOOL update_manual;
static BOOL update_attempted;
static BOOL update_expired;
static BOOL update_deferred;
static BOOL update_stopped;

static unsigned int __stdcall UpdateWorker (void *unused)
{
	HINTERNET session = NULL;
	HINTERNET connection = NULL;
	HINTERNET request = NULL;
	DWORD disabled = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES |
		WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_KEEP_ALIVE;
	DWORD header_limit = 16U * 1024U;
	DWORD response_timeout = 4000;
	DWORD status = 0;
	DWORD status_size = sizeof (status);
	WCHAR location[160] = {0};
	DWORD location_size = sizeof (location);
	enum update_result result = UPDATE_FAILED;

	(void)unused;
	session = WinHttpOpen (APP_NAME, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
		WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);

	if (!session || !WinHttpSetTimeouts (session, 2500, 2500, 2500, 2500))
		goto done;

	connection = WinHttpConnect (session, L"github.com", INTERNET_DEFAULT_HTTPS_PORT, 0);

	if (!connection)
		goto done;

	// The documented /releases/latest points to the latest published stable release.
	// A HEAD request returns only headers; don't follow Location or read a body.
	request = WinHttpOpenRequest (connection, L"HEAD", UPDATE_LATEST_PATH, NULL,
		WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE);

	if (!request ||
		!WinHttpSetOption (request, WINHTTP_OPTION_DISABLE_FEATURE, &disabled, sizeof (disabled)) ||
		!WinHttpSetOption (request, WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE, &header_limit, sizeof (header_limit)) ||
		!WinHttpSetOption (request, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, &response_timeout, sizeof (response_timeout)))
		goto done;

	if (!WinHttpSendRequest (request, WINHTTP_NO_ADDITIONAL_HEADERS, 0,
		WINHTTP_NO_REQUEST_DATA, 0, 0, 0) || !WinHttpReceiveResponse (request, NULL))
		goto done;

	if (!WinHttpQueryHeaders (request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
		WINHTTP_HEADER_NAME_BY_INDEX, &status, &status_size, WINHTTP_NO_HEADER_INDEX))
		goto done;

	if (status != 302 && status != 307 && status != 301 && status != 308)
		goto done;

	if (WinHttpQueryHeaders (request, WINHTTP_QUERY_LOCATION, WINHTTP_HEADER_NAME_BY_INDEX,
		location, &location_size, WINHTTP_NO_HEADER_INDEX))
		result = update_compare_location (location, APP_VERSION);

done:
	if (request)
		WinHttpCloseHandle (request);

	if (connection)
		WinHttpCloseHandle (connection);

	if (session)
		WinHttpCloseHandle (session);

	return (unsigned int)result;
}

static BOOL UpdateVisible (HWND hwnd)
{
	return IsWindowVisible (hwnd) && !IsIconic (hwnd);
}

static VOID UpdateReport (HWND hwnd, enum update_result result, BOOL manual)
{
	if (update_stopped || !UpdateVisible (hwnd))
		return;

	if (result == UPDATE_AVAILABLE)
	{
		// Use only the fixed project URL, never a response-derived shell argument.
		if (MessageBoxW (hwnd, _r_locale_getstring (IDS_FORK_UPDATE_AVAILABLE), APP_NAME,
			MB_YESNO | MB_ICONINFORMATION | MB_DEFBUTTON2) == IDYES && !update_stopped)
			_r_shell_opendefault (UPDATE_LATEST_URL);
	}
	else if (manual)
	{
		MessageBoxW (hwnd, _r_locale_getstring (result == UPDATE_CURRENT ?
			IDS_FORK_UPDATE_CURRENT : IDS_FORK_UPDATE_FAILED), APP_NAME,
			MB_OK | (result == UPDATE_CURRENT ? MB_ICONINFORMATION : MB_ICONWARNING));
	}
}

VOID UpdateOnVisible (HWND hwnd)
{
	if (update_stopped || !UpdateVisible (hwnd))
		return;

	if (update_deferred && GetForegroundWindow () == hwnd)
	{
		update_deferred = FALSE;

		if (_r_config_getboolean_ex (UPDATE_AUTO_SETTING, TRUE, NULL))
			UpdateReport (hwnd, UPDATE_AVAILABLE, FALSE);
	}

	if (!update_attempted)
	{
		update_attempted = TRUE;

		if (_r_config_getboolean_ex (UPDATE_AUTO_SETTING, TRUE, NULL))
			UpdateCheck (hwnd, FALSE);
	}
}

VOID UpdateCheck (HWND hwnd, BOOL manual)
{
	if (update_stopped)
		return;

	update_attempted = TRUE;
	update_deferred = FALSE;

	if (update_thread)
	{
		// A manual click can reuse a launch check in flight.
		if (!update_expired)
			update_manual |= manual;
		else if (manual)
			UpdateReport (hwnd, UPDATE_FAILED, TRUE);

		return;
	}

	if (SetTimer (hwnd, UPDATE_TIMER_ID, UPDATE_POLL_MS, NULL))
	{
		update_expired = FALSE;
		update_manual = manual;
		update_deadline = GetTickCount64 () + UPDATE_UI_TIMEOUT_MS;
		update_thread = (HANDLE)_beginthreadex (NULL, 0, &UpdateWorker, NULL, 0, NULL);

		if (update_thread)
			return;

		KillTimer (hwnd, UPDATE_TIMER_ID);
	}

	if (manual)
		UpdateReport (hwnd, UPDATE_FAILED, TRUE);
}

VOID UpdatePoll (HWND hwnd)
{
	DWORD waited;
	DWORD result = UPDATE_FAILED;
	BOOL manual;

	if (!update_thread || update_stopped)
		return;

	waited = WaitForSingleObject (update_thread, 0);

	if (waited == WAIT_TIMEOUT)
	{
		if (!update_expired && GetTickCount64 () >= update_deadline)
		{
			update_expired = TRUE;

			if (update_manual)
				UpdateReport (hwnd, UPDATE_FAILED, TRUE);
		}

		// The worker releases its WinHTTP handles after its network phase timeouts.
		return;
	}

	if (waited == WAIT_OBJECT_0 && !update_expired && GetTickCount64 () < update_deadline)
		GetExitCodeThread (update_thread, &result);

	CloseHandle (update_thread);
	update_thread = NULL;
	KillTimer (hwnd, UPDATE_TIMER_ID);

	if (update_expired)
		return;

	manual = update_manual;

	if (!manual)
	{
		if (result != UPDATE_AVAILABLE || !_r_config_getboolean_ex (UPDATE_AUTO_SETTING, TRUE, NULL))
			return;

		if (!UpdateVisible (hwnd) || GetForegroundWindow () != hwnd)
		{
			update_deferred = TRUE;
			return;
		}
	}

	UpdateReport (hwnd, (enum update_result)result, manual);
}

VOID UpdateStop (HWND hwnd)
{
	update_stopped = TRUE;
	KillTimer (hwnd, UPDATE_TIMER_ID);

	if (update_thread)
	{
		// No join or queued pointer: the worker only owns local WinHTTP handles.
		CloseHandle (update_thread);
		update_thread = NULL;
	}
}
