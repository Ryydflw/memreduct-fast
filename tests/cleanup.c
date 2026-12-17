// Mem Reduct Fast — native window responsiveness test.
// Only this separate console target replaces the privileged system operations.
#include "main.h"
#include "rapp.h"
#include <process.h>

#define TEST_PING (WM_APP + 71)
#define CHECK(expr) do { if (!(expr)) { fprintf (stderr, "FAIL line %d: %s\n", __LINE__, #expr); exit (1); } } while (0)

static HWND test_window;
static volatile LONG calls;
static DWORD delay_ms = 1200;
static LARGE_INTEGER frequency;

static NTSTATUS test_operation (SYSTEM_INFORMATION_CLASS type, PVOID buffer, ULONG length)
{
	LARGE_INTEGER now;

	InterlockedIncrement (&calls);
	QueryPerformanceCounter (&now);
	CHECK (PostMessageW (test_window, TEST_PING, (WPARAM)now.QuadPart, 0));
	Sleep (delay_ms);

	return STATUS_SUCCESS;
}

#define _r_sys_iselevated() TRUE
#define _r_sys_setprocessprivilege(...) ((void)0)
#define _r_app_runasadmin() FALSE
#define NtSetSystemInformation test_operation
#define FindFirstVolumeW(...) INVALID_HANDLE_VALUE
#define _r_show_confirmmessage(...) TRUE
#define _r_show_message(...) ((void)0)
#define _r_tray_popup(...) ((void)0)
#include "../src/main.c"

static double elapsed_ms (LONGLONG start)
{
	LARGE_INTEGER now;

	QueryPerformanceCounter (&now);
	return (now.QuadPart - start) * 1000.0 / frequency.QuadPart;
}

int main (void)
{
	LARGE_INTEGER start;
	MSG msg;
	double command_ms, ping_ms = -1.0;

	CHECK (QueryPerformanceFrequency (&frequency));
	_r_app_initialize_controls ();
	CHECK (_r_app_initialize_com ());
	_r_app_initialize_components ();
	_r_config_setulong (L"ReductMask2", REDUCT_WORKING_SET);
	_r_config_setboolean (L"AutoreductEnable", FALSE);
	_r_config_setboolean (L"AutoreductIntervalEnable", FALSE);
	_r_config_setboolean (L"BalloonCleanResults", FALSE);

	test_window = CreateDialogParamW (GetModuleHandleW (NULL), MAKEINTRESOURCEW (IDD_MAIN), NULL, &DlgProc, 0);
	CHECK (test_window);
	_app_iconinit (_r_dc_gettaskbardpi ());
	SendMessageW (test_window, RM_LOCALIZE, 0, 0);
	QueryPerformanceCounter (&start);
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	command_ms = elapsed_ms (start.QuadPart);

	while (elapsed_ms (start.QuadPart) < 5000)
	{
		while (PeekMessageW (&msg, NULL, 0, 0, PM_REMOVE))
		{
			if (msg.message == TEST_PING)
				ping_ms = elapsed_ms ((LONGLONG)msg.wParam);

			DispatchMessageW (&msg);
		}

		if (ping_ms >= 0 && IsWindowEnabled (GetDlgItem (test_window, IDC_CLEAN)))
			break;

		MsgWaitForMultipleObjects (0, NULL, FALSE, 20, QS_ALLINPUT);
	}

	CHECK (calls == 1 && ping_ms >= 0);
	printf ("native_delay_ms=%lu command_ms=%.3f ping_ms=%.3f\n", delay_ms, command_ms, ping_ms);
	DestroyWindow (test_window);
	CoUninitialize ();
	return 0;
}
