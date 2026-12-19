// Mem Reduct Fast, 2026-12-17. Separate console target, never shipped in the app.
// The native dialog, commands, scheduler, worker, timers and result handling
// are real. No test sends a system-wide purge or volume write request.
#include "main.h"
#include "rapp.h"
#include <process.h>

#define TEST_PING (WM_APP + 71)
#define CHECK(expr) do { if (!(expr)) { fprintf (stderr, "FAIL line %d: %s\n", __LINE__, #expr); exit (1); } } while (0)

static HWND test_window;
static DWORD ui_thread, operation_thread;
static volatile LONG calls;
static DWORD delay_ms;
static LARGE_INTEGER frequency;
static double ping_ms;
static BOOLEAN refuse, nested, fail_timer, fail_thread, elevated = TRUE;
static BOOLEAN trim_self, simulate_failure, measure_gain, fail_measurement;
static ULONG memory_reads, notifications, confirmations;
static WCHAR notification[512], confirmed[512], guard_name[64], tray_text[128];
static DWORD volume_error;
static ULONG flushes, closes, known_mask;
static SIZE_T before_trim, after_trim;

static double elapsed_ms (LONGLONG start)
{
	LARGE_INTEGER now;

	QueryPerformanceCounter (&now);
	return (now.QuadPart - start) * 1000.0 / frequency.QuadPart;
}

static NTSTATUS test_operation (SYSTEM_INFORMATION_CLASS type, PVOID buffer, ULONG length)
{
	LARGE_INTEGER now;
	PROCESS_MEMORY_COUNTERS info = {0};

	operation_thread = GetCurrentThreadId ();
	InterlockedIncrement (&calls);
	QueryPerformanceCounter (&now);
	CHECK (PostMessageW (test_window, TEST_PING, now.LowPart, now.HighPart));

	switch (type)
	{
		case SystemMemoryListInformation:
			CHECK (length == sizeof (SYSTEM_MEMORY_LIST_COMMAND));

			switch (*(SYSTEM_MEMORY_LIST_COMMAND *)buffer)
			{
				case MemoryEmptyWorkingSets:
					known_mask |= REDUCT_WORKING_SET;
					break;
				case MemoryFlushModifiedList:
					known_mask |= REDUCT_MODIFIED_LIST;
					break;
				case MemoryPurgeStandbyList:
					known_mask |= REDUCT_STANDBY_LIST;
					break;
				case MemoryPurgeLowPriorityStandbyList:
					known_mask |= REDUCT_STANDBY_PRIORITY0_LIST;
					break;
				default:
					CHECK (FALSE);
			}

			break;

		case SystemFileCacheInformationEx:
			CHECK (length == sizeof (SYSTEM_FILECACHE_INFORMATION));
			CHECK (((PSYSTEM_FILECACHE_INFORMATION)buffer)->MaximumWorkingSet == MAXSIZE_T);
			known_mask |= REDUCT_SYSTEM_FILE_CACHE;
			break;

		case SystemRegistryReconciliationInformation:
			CHECK (!buffer && !length);
			known_mask |= REDUCT_REGISTRY_CACHE;
			break;

		case SystemCombinePhysicalMemoryInformation:
			CHECK (length == sizeof (MEMORY_COMBINE_INFORMATION_EX));
			known_mask |= REDUCT_COMBINE_MEMORY_LISTS;
			break;

		default:
			CHECK (FALSE);
	}

	if (trim_self)
	{
		// Exercise a real Windows working-set trim on this test process only.
		CHECK (GetProcessMemoryInfo (GetCurrentProcess (), &info, sizeof (info)));
		before_trim = info.WorkingSetSize;
		CHECK (EmptyWorkingSet (GetCurrentProcess ()));
		CHECK (GetProcessMemoryInfo (GetCurrentProcess (), &info, sizeof (info)));
		after_trim = info.WorkingSetSize;
	}

	if (delay_ms)
		Sleep (delay_ms);

	if (simulate_failure && type == SystemFileCacheInformationEx)
		return STATUS_ACCESS_DENIED;

	return STATUS_SUCCESS;
}

static BOOL test_memory (LPMEMORYSTATUSEX memory)
{
	if (fail_measurement)
		return FALSE;

	memory->ullAvailPhys = 1024ULL * 1024 * 512;

	if (++memory_reads % 2)
		memory->ullAvailPhys += measure_gain ? 0 : 4096;
	else
		memory->ullAvailPhys += measure_gain ? 4096 : 0;

	return TRUE;
}

static BOOLEAN test_confirm (HWND hwnd, LPCWSTR text)
{
	CHECK (GetCurrentThreadId () == ui_thread);
	confirmations++;
	_r_str_copy (confirmed, RTL_NUMBER_OF (confirmed), text);

	if (nested)
	{
		nested = FALSE;
		SendMessageW (hwnd, WM_HOTKEY, UID, 0);
	}

	return !refuse;
}

static VOID test_notify (LPCWSTR text)
{
	CHECK (GetCurrentThreadId () == ui_thread);
	notifications++;
	_r_str_copy (notification, RTL_NUMBER_OF (notification), text);
}

static HANDLE test_first_volume (LPWSTR path, DWORD count)
{
	_r_str_copy (path, count, L"test-volume\\");
	return (HANDLE)(ULONG_PTR)1;
}

static HANDLE test_open_volume (LPCWSTR path)
{
	CHECK (wcscmp (path, L"test-volume") == 0);
	return (HANDLE)(ULONG_PTR)2;
}

static BOOL test_flush (HANDLE file)
{
	CHECK (file == (HANDLE)(ULONG_PTR)2);
	known_mask |= REDUCT_MODIFIED_FILE_CACHE;
	flushes++;
	SetLastError (volume_error);
	return volume_error == ERROR_SUCCESS;
}

static BOOL test_close (HANDLE object)
{
	CHECK (object == (HANDLE)(ULONG_PTR)1 || object == (HANDLE)(ULONG_PTR)2);
	closes++;
	return TRUE;
}

static UINT_PTR test_timer (HWND hwnd, UINT_PTR id, UINT period, TIMERPROC callback)
{
	if (fail_timer && id == CLEANUP_TIMER_ID)
		return 0;

	return SetTimer (hwnd, id, period, callback);
}

static uintptr_t test_thread (unsigned (__stdcall *callback)(void *), void *context)
{
	return fail_thread ? 0 : _beginthreadex (NULL, 0, callback, context, 0, NULL);
}

#define NtSetSystemInformation test_operation
#define GlobalMemoryStatusEx test_memory
#define FindFirstVolumeW test_first_volume
#define GetDriveTypeW(path) DRIVE_FIXED
#define CreateFileW(path, ...) test_open_volume (path)
#define FlushFileBuffers test_flush
#define FindNextVolumeW(...) (SetLastError (ERROR_NO_MORE_FILES), FALSE)
#define CloseHandle test_close
#define FindVolumeClose test_close
#include "../src/cleanup.c"
#undef CloseHandle
#undef CreateFileW

#define _r_sys_iselevated() elevated
#define _r_sys_setprocessprivilege(...) ((void)0)
#define _r_app_runasadmin() FALSE
#define _r_show_confirmmessage(hwnd, title, text, ...) test_confirm (hwnd, text)
#define _r_show_message(hwnd, flags, title, text) test_notify (text)
#define _r_tray_popup(hwnd, guid, flags, title, text) test_notify (text)
static VOID test_tray_tooltip (HWND hwnd, LPCGUID guid, HICON icon, LPCWSTR format, ...)
{
	PR_STRING text;
	va_list args;

	UNREFERENCED_PARAMETER (hwnd);
	UNREFERENCED_PARAMETER (guid);
	UNREFERENCED_PARAMETER (icon);
	va_start (args, format);
	text = _r_format_string_v (format, args);
	va_end (args);
	_r_str_copy (tray_text, RTL_NUMBER_OF (tray_text), text->buffer);
	_r_obj_dereference (text);
}

#define _r_tray_setinfoformat test_tray_tooltip
#define _r_tray_destroy(...) ((void)0)
#define SetTimer test_timer
#define _beginthreadex(a, b, callback, context, c, d) test_thread (callback, context)
#define CreateMutexW(a, b, name) CreateMutexW (a, b, guard_name)
#include "../src/main.c"
#undef CreateMutexW

static VOID pump (BOOLEAN until_ping)
{
	LARGE_INTEGER start, sent;
	MSG msg;

	QueryPerformanceCounter (&start);

	do
	{
		while (PeekMessageW (&msg, NULL, 0, 0, PM_REMOVE))
		{
			if (msg.message == TEST_PING)
			{
				sent.LowPart = (DWORD)msg.wParam;
				sent.HighPart = (LONG)msg.lParam;
				ping_ms = elapsed_ms (sent.QuadPart);
			}

			DispatchMessageW (&msg);
		}

		if (until_ping ? ping_ms >= 0.0 : !cleanup.busy)
			return;

		CHECK (elapsed_ms (start.QuadPart) < 6500);
		MsgWaitForMultipleObjects (0, NULL, FALSE, 20, QS_ALLINPUT);
	}
	while (TRUE);
}

static VOID expect_idle (VOID)
{
	WCHAR label[128];

	CHECK (!cleanup.busy && !cleanup.thread && !cleanup.guard);
	CHECK (IsWindowEnabled (GetDlgItem (test_window, IDC_CLEAN)));
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, _r_locale_getstring (IDS_CLEAN)));
}

static VOID test_languages (VOID)
{
	HMENU languages;
	PR_STRING missing_pack;
	HWND general;
	WCHAR label[128];
	UINT english = IDX_LANGUAGE, russian = IDX_LANGUAGE + 1, french = 0;

	missing_pack = _r_format_string (L"%s\\%s-missing.lng", _r_app_getdirectory ()->buffer, guard_name);
	CHECK (!_r_fs_exists (&missing_pack->sr));
	_r_config_setstring (L"Language", NULL);
	_r_locale_initialize_from_path (missing_pack);
	SendMessageW (test_window, RM_LOCALIZE, 0, 0);
	CHECK (_r_locale_getcount () == 0);

	CHECK (!wcscmp (_r_locale_getstring (IDS_CLEAN), L"Очистить память"));
	CHECK (!wcscmp (_r_locale_getstring (IDS_VERSION_LABEL), L"Версия"));
	CHECK (!wcscmp (_r_locale_getstring (IDS_MINUTES), L"мин"));
	CHECK (!wcscmp (_app_getcleanupreason (SOURCE_MANUAL), L"Очистка вручную"));
	CHECK (_app_parseargs (CmdlineHelp));
	CHECK (wcsstr (notification, L"-clean:full") && wcsstr (notification, L"очистить все"));

	languages = GetSubMenu (GetSubMenu (GetMenu (test_window), LANG_SUBMENU), LANG_MENU);
	CHECK (languages && GetMenuItemCount (languages) == 2);
	CHECK (GetMenuItemID (languages, 0) == english && GetMenuItemID (languages, 1) == russian);
	CHECK ((GetMenuState (languages, russian, MF_BYCOMMAND) & MF_CHECKED) != 0);
	CHECK (GetMenuStringW (languages, russian, label, RTL_NUMBER_OF (label), MF_BYCOMMAND) > 0);
	CHECK (!wcscmp (label, L"Русский"));

	tray_has_snapshot = TRUE;
	SendMessageW (test_window, RM_LOCALIZE, 0, 0);
	CHECK (wcsstr (tray_text, L"Физическая память") != NULL);

	// Change through the main menu and inspect controls before reloading configuration.
	SendMessageW (test_window, WM_COMMAND, english, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Clean memory"));
	CHECK (wcsstr (tray_text, L"Physical memory") != NULL);
	CHECK (!wcscmp (_r_locale_getstring (IDS_VERSION_LABEL), L"Version"));
	CHECK (_app_parseargs (CmdlineHelp) && wcsstr (notification, L"clean all supported"));

	_r_locale_initialize_from_path (missing_pack);
	CHECK (!wcscmp (_r_locale_getstring (IDS_CLEAN), L"Clean memory"));

	// Choose Russian via the actual Settings combo handler with no pack installed.
	general = CreateDialogParamW (GetModuleHandleW (NULL), MAKEINTRESOURCEW (IDD_SETTINGS_GENERAL), test_window, &SettingsProc, 0);
	CHECK (general);
	SendMessageW (general, RM_LOCALIZE, IDD_SETTINGS_GENERAL, 0);
	CHECK (_r_combobox_getcurrentitem (general, IDC_LANGUAGE) == 0);
	_r_combobox_setcurrentitem (general, IDC_LANGUAGE, 1);
	SendMessageW (general, WM_COMMAND, MAKEWPARAM (IDC_LANGUAGE, CBN_SELCHANGE), (LPARAM)GetDlgItem (general, IDC_LANGUAGE));
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Очистить память"));
	_r_locale_initialize_from_path (missing_pack);
	CHECK (!_wcsicmp (app_global.locale.current_name->buffer, L"Russian"));
	CHECK (!wcscmp (_r_locale_getstring (IDS_CLEAN), L"Очистить память"));
	DestroyWindow (general);
	_r_obj_dereference (missing_pack);

	// Restore the real pack for subsequent tests and verify Russian is not duplicated.
	_r_locale_initialize ();
	SendMessageW (test_window, RM_LOCALIZE, 0, 0);
	CHECK (_r_obj_gethashtablesize (app_global.locale.external_table) == 0);
	CHECK (GetMenuItemID (languages, 1) == russian);
	for (INT i = 3; i < GetMenuItemCount (languages); ++i)
	{
		CHECK (GetMenuStringW (languages, i, label, RTL_NUMBER_OF (label), MF_BYPOSITION) > 0);
		CHECK (wcscmp (label, L"Русский") != 0);

		if (!wcscmp (label, L"French"))
			french = GetMenuItemID (languages, i);
	}

	CHECK (french > russian && french != (UINT)-1);
	SendMessageW (test_window, WM_COMMAND, french, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Nettoyer la mémoire"));
	CHECK (_r_obj_gethashtablesize (app_global.locale.external_table) > 0);
	CHECK (_r_obj_gethashtablesize (app_global.locale.external_table) < 256);
	SendMessageW (test_window, WM_COMMAND, russian, 0);
	CHECK (_r_obj_gethashtablesize (app_global.locale.external_table) == 0);
	printf ("PASS built-in Russian and English, live menu and combo, tray, saved choices and command help\n");
}

static VOID test_responsive (VOID)
{
	LARGE_INTEGER start;
	WCHAR label[128];
	double command_ms;
	LONG count = calls;

	delay_ms = 1200;
	ping_ms = -1.0;
	QueryPerformanceCounter (&start);
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	command_ms = elapsed_ms (start.QuadPart);
	CHECK (cleanup.thread && cleanup.busy && command_ms < 500);
	CHECK (!IsWindowEnabled (GetDlgItem (test_window, IDC_CLEAN)));
	pump (TRUE);
	CHECK (ping_ms >= 0 && ping_ms < 500);
	printf ("native_delay_ms=%lu command_ms=%.3f ping_ms=%.3f\n", delay_ms, command_ms, ping_ms);

	for (ULONG i = 0; i < 25; i++)
	{
		SendMessageW (test_window, WM_COMMAND, IDOK, 0);
		SendMessageW (test_window, WM_HOTKEY, UID, 0);
		SendMessageW (test_window, WM_COMMAND, IDM_TRAY_CLEAN, 0);
		SendMessageW (test_window, WM_COMMAND, IDM_CLEAN_MODIFIEDLIST, 0);
		_app_timercallback (test_window, WM_TIMER, UID, 0);
	}

	SendMessageW (test_window, WM_COMMAND, IDX_LANGUAGE, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (wcsstr (label, L"Cleaning memory") && wcsstr (label, L"1/1"));
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN_STATUS, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Working sets"));
	SendMessageW (test_window, WM_COMMAND, IDX_LANGUAGE + 1, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN, label, RTL_NUMBER_OF (label)));
	CHECK (wcsstr (label, L"Очистка памяти") && wcsstr (label, L"1/1"));
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN_STATUS, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Рабочие наборы процессов"));
	pump (FALSE);
	CHECK (operation_thread != ui_thread && calls == count + 1);
	CHECK (cleanup.job.elapsed_ms >= 1150 && cleanup.job.released == 0);
	expect_idle ();
	delay_ms = 0;
}

static VOID test_routes (VOID)
{
	WCHAR label[128];
	LONG count = calls;
	ULONG notices = notifications;
	HANDLE other;

	refuse = nested = TRUE;
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	CHECK (calls == count && !nested && !cleanup.busy);
	refuse = FALSE;

	elevated = FALSE;
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	CHECK (calls == count && notifications == notices + 1);
	elevated = TRUE;
	expect_idle ();

	other = CreateMutexW (NULL, FALSE, guard_name);
	CHECK (other);
	_app_memoryclean (NULL, SOURCE_CMDLINE, REDUCT_WORKING_SET);
	CHECK (command_exit == ERROR_BUSY && calls == count);
	CloseHandle (other);
	expect_idle ();

	fail_timer = TRUE;
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	CHECK (calls == count && !wcscmp (notification, _r_locale_getstring (IDS_CLEAN_START_FAILED)));
	expect_idle ();
	fail_timer = FALSE;

	fail_thread = TRUE;
	SendMessageW (test_window, WM_HOTKEY, UID, 0);
	CHECK (calls == count);
	expect_idle ();
	fail_thread = FALSE;

	measure_gain = TRUE;
	SendMessageW (test_window, WM_HOTKEY, UID, 0);
	pump (FALSE);
	CHECK (calls == ++count && cleanup.job.released == 4096 && cleanup.source == SOURCE_HOTKEY);
	expect_idle ();

	SendMessageW (test_window, WM_COMMAND, IDM_CLEAN_STANDBYLISTPRIORITY0, 0);
	pump (FALSE);
	CHECK (calls == ++count && cleanup.job.succeeded == REDUCT_STANDBY_PRIORITY0_LIST);
	CHECK (cleanup.source == SOURCE_REGION && operation_thread != ui_thread);
	expect_idle ();

	_r_config_setulong (L"ReductMask2", 0);
	SendMessageW (test_window, WM_COMMAND, IDM_TRAY_CLEAN, 0);
	CHECK (calls == count && !wcscmp (notification, _r_locale_getstring (IDS_NO_REGIONS)));
	SendMessageW (test_window, WM_COMMAND, IDX_LANGUAGE, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN_STATUS, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Select at least one memory region in Settings."));
	SendMessageW (test_window, WM_COMMAND, IDX_LANGUAGE + 1, 0);
	CHECK (GetDlgItemTextW (test_window, IDC_CLEAN_STATUS, label, RTL_NUMBER_OF (label)));
	CHECK (!wcscmp (label, L"Выберите хотя бы одну область памяти в настройках."));
	expect_idle ();

	_r_config_setulong (L"ReductMask2", REDUCT_MASK_DEFAULT);
	known_mask = 0;
	SendMessageW (test_window, WM_COMMAND, IDM_TRAY_CLEAN, 0);
	_r_config_setulong (L"ReductMask2", REDUCT_MODIFIED_FILE_CACHE);
	pump (FALSE);
	CHECK (known_mask == REDUCT_MASK_DEFAULT && calls == count + 3 && !flushes);
	CHECK (cleanup.job.succeeded == REDUCT_MASK_DEFAULT && cleanup.job.stage == 3);
	expect_idle ();

	volume_error = ERROR_ACCESS_DENIED;
	_r_config_setlong64 (L"StatisticLastReduct", 19);
	SendMessageW (test_window, WM_COMMAND, IDC_CLEAN, 0);
	pump (FALSE);
	CHECK (wcsstr (confirmed, _r_locale_getstring (IDS_REGION_MODIFIEDFILECACHE)));
	CHECK (flushes == 1 && closes == 2 && !cleanup.job.succeeded);
	CHECK (cleanup.job.failed == REDUCT_MODIFIED_FILE_CACHE && wcsstr (notification, L"0x00000005"));
	CHECK (_r_config_getlong64 (L"StatisticLastReduct", 0) == 19);
	volume_error = 0;

	known_mask = 0;
	_app_memoryclean (NULL, SOURCE_CMDLINE, REDUCT_MASK_ALL);
	CHECK (operation_thread == ui_thread && command_exit == ERROR_SUCCESS);
	CHECK (known_mask == (REDUCT_MASK_ALL & ~REDUCT_STANDBY_PRIORITY0_LIST) && cleanup.job.stage == 7);
	CHECK (flushes == 2 && closes == 4);

	simulate_failure = TRUE;
	_app_memoryclean (NULL, SOURCE_CMDLINE, REDUCT_MASK_DEFAULT);
	CHECK (command_exit == ERROR_PARTIAL_COPY && cleanup.job.failed == REDUCT_SYSTEM_FILE_CACHE);
	CHECK (wcsstr (notification, _r_locale_getstring (IDS_PARTIAL)) && wcsstr (notification, L"0xC0000022"));
	_app_memoryclean (NULL, SOURCE_CMDLINE, REDUCT_SYSTEM_FILE_CACHE);
	CHECK (command_exit == ERROR_GEN_FAILURE && !cleanup.job.succeeded);
	simulate_failure = FALSE;

	fail_measurement = TRUE;
	_app_memoryclean (NULL, SOURCE_CMDLINE, REDUCT_WORKING_SET);
	CHECK (!cleanup.job.measured && !wcscmp (notification, _r_locale_getstring (IDS_UNMEASURED)));
	fail_measurement = FALSE;
	expect_idle ();
	printf ("PASS commands, confirmation, process lock, errors, mask snapshot, volume handles and CLI\n");
}

static VOID test_auto (VOID)
{
	LONG count = calls;

	CHECK (REDUCT_MASK_DEFAULT == (REDUCT_WORKING_SET | REDUCT_SYSTEM_FILE_CACHE | REDUCT_STANDBY_PRIORITY0_LIST));
	CHECK (_app_cleanup_mask (REDUCT_MASK_FREEZES, TRUE, FALSE) == 0);
	CHECK (_app_cleanup_mask (REDUCT_MASK_FREEZES, TRUE, TRUE) == REDUCT_MASK_FREEZES);
	CHECK (_app_cleanup_mask (REDUCT_STANDBY_LIST | REDUCT_STANDBY_PRIORITY0_LIST, TRUE, FALSE) == REDUCT_STANDBY_PRIORITY0_LIST);
	CHECK (_app_cleanup_mask (0xFFFF0000, FALSE, FALSE) == 0);

	_r_config_setboolean (L"AutoreductEnable", TRUE);
	_r_config_setulong (L"AutoreductValue", 1);
	_r_config_setulong (L"ReductMask2", REDUCT_WORKING_SET | REDUCT_MASK_FREEZES);
	_r_config_setboolean (L"IsAllowStandbyListCleanup", FALSE);
	_r_config_setlong64 (L"StatisticLastReduct", _r_unixtime_now ());
	cleanup.next_auto = 0;
	_app_timercallback (test_window, 0, UID, 0);
	CHECK (!cleanup.busy && calls == count);

	_r_config_setlong64 (L"StatisticLastReduct", _r_unixtime_now () - AUTO_COOLDOWN_SECONDS);
	_app_timercallback (test_window, 0, UID, 0);
	pump (FALSE);
	CHECK (calls == ++count && cleanup.source == SOURCE_AUTO && cleanup.job.mask == REDUCT_WORKING_SET);
	CHECK (cleanup.next_auto > GetTickCount64 () + 58000);

	_r_config_setlong64 (L"StatisticLastReduct", 0);

	for (INT i = 0; i < 10; i++)
		_app_timercallback (test_window, 0, UID, 0);

	CHECK (!cleanup.busy && calls == count);
	_r_config_setboolean (L"AutoreductEnable", FALSE);
	_r_config_setboolean (L"AutoreductIntervalEnable", TRUE);
	_r_config_setlong64 (L"AutoreductIntervalValue", 120);
	_r_config_setlong64 (L"StatisticLastReduct", _r_unixtime_now () - 3600);
	cleanup.next_auto = 0;
	_app_timercallback (test_window, 0, UID, 0);
	CHECK (!cleanup.busy && calls == count);

	_r_config_setlong64 (L"StatisticLastReduct", _r_unixtime_now () - 7200);
	_app_timercallback (test_window, 0, UID, 0);
	pump (FALSE);
	CHECK (calls == ++count);
	_r_config_setboolean (L"AutoreductIntervalEnable", FALSE);

	_app_generate_array (intervals_arr, RTL_NUMBER_OF (intervals_arr), 120, 1440);
	CHECK (intervals_arr[10] == 120 && intervals_arr[12] == 122);
	_app_generate_array (limits_arr, RTL_NUMBER_OF (limits_arr), 1, 99);
	CHECK (limits_arr[4] == 1 && limits_arr[12] == 80);
	expect_idle ();
	printf ("PASS defaults, automatic exclusions, cooldown, interval and tray settings\n");
}

static VOID test_self_trim (VOID)
{
	const SIZE_T bytes = 32 * 1024 * 1024;
	PBYTE scratch = VirtualAlloc (NULL, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);

	CHECK (scratch);
	memset (scratch, 0x5a, bytes);
	trim_self = TRUE;
	_app_memoryclean (test_window, SOURCE_HOTKEY, REDUCT_WORKING_SET);
	pump (FALSE);
	trim_self = FALSE;
	CHECK (operation_thread != ui_thread && after_trim < before_trim);
	CHECK (scratch[bytes - 1] == 0x5a && VirtualFree (scratch, 0, MEM_RELEASE));
	printf ("PASS process-only Windows trim: %zu -> %zu bytes\n", before_trim, after_trim);
}

static VOID test_stress (VOID)
{
	DWORD before, after;
	LONG count = calls;

	CHECK (GetProcessHandleCount (GetCurrentProcess (), &before));

	for (INT i = 0; i < 40; i++)
	{
		_app_memoryclean (test_window, SOURCE_HOTKEY, REDUCT_WORKING_SET);
		SendMessageW (test_window, WM_TIMER, CLEANUP_TIMER_ID, 0);
		pump (FALSE);
		expect_idle ();
	}

	CHECK (GetProcessHandleCount (GetCurrentProcess (), &after));
	CHECK (calls == count + 40 && after <= before + 2);
	printf ("PASS 40 sequential runs, process handles: %lu -> %lu\n", before, after);
}

static VOID test_exit (VOID)
{
	LARGE_INTEGER start;
	LONG count = calls;

	delay_ms = 500;
	ping_ms = -1.0;
	_app_memoryclean (test_window, SOURCE_HOTKEY, REDUCT_MASK_DEFAULT);
	pump (TRUE);
	QueryPerformanceCounter (&start);
	SendMessageW (test_window, WM_COMMAND, IDM_TRAY_EXIT, 0);
	CHECK (elapsed_ms (start.QuadPart) < 300 && cleanup.exiting && IsWindow (test_window));
	pump (FALSE);
	CHECK (!IsWindow (test_window) && !cleanup.thread && !cleanup.guard && calls == count + 1);
	printf ("PASS nonblocking exit, skipped pending stages\n");
}

int __cdecl main (int argc, char **argv)
{
	BOOLEAN visual = argc == 2 && !strcmp (argv[1], "--visual");

	CHECK (QueryPerformanceFrequency (&frequency));
	ui_thread = GetCurrentThreadId ();
	_r_str_printf (guard_name, RTL_NUMBER_OF (guard_name), L"memreduct-fast-test-%lu", GetCurrentProcessId ());
	_r_app_initialize_controls ();
	CHECK (_r_app_initialize_com ());
	_r_app_initialize_components ();
	_r_config_setulong (L"ReductMask2", REDUCT_WORKING_SET);
	_r_config_setboolean (L"AutoreductEnable", FALSE);
	_r_config_setboolean (L"AutoreductIntervalEnable", FALSE);
	_r_config_setboolean (L"BalloonCleanResults", FALSE);
	_r_config_setboolean (L"LogCleanResults", FALSE);
	_r_config_setlong (L"ErrorLevel", LOG_LEVEL_DISABLED);
	// Model a clean profile on Windows using English. Do not touch the real app's INI.
	_r_obj_swapreference (&app_global.locale.default_name, app_global.locale.resource_name);
	_r_config_setstring (L"Language", NULL);
	_r_locale_initialize ();
	test_window = CreateDialogParamW (GetModuleHandleW (NULL), MAKEINTRESOURCEW (IDD_MAIN), NULL, &DlgProc, 0);
	CHECK (test_window);
	_r_app_sethwnd (test_window);
	_app_iconinit (_r_dc_gettaskbardpi ());
	SendMessageW (test_window, RM_LOCALIZE, 0, 0);

	if (visual)
	{
		// Exercise the actual controls for a visual test without modifying system memory.
		_r_wnd_center (test_window, NULL);
		ShowWindow (test_window, SW_SHOWNOACTIVATE);
		_app_timercallback (test_window, 0, UID, 0);
		SetWindowTextW (test_window, L"Mem Reduct Fast [UI test]");
		measure_gain = TRUE;
		delay_ms = 6000;
		_app_memoryclean (test_window, SOURCE_MANUAL, REDUCT_MASK_DEFAULT);
		return _r_wnd_message_callback (test_window, MAKEINTRESOURCEW (IDA_MAIN));
	}

	expect_idle ();
	test_responsive ();

	if (argc == 2 && !strcmp (argv[1], "--benchmark"))
	{
		DestroyWindow (test_window);
		return 0;
	}

	test_languages ();
	test_routes ();
	test_auto ();
	test_self_trim ();
	test_stress ();
	test_exit ();
	CoUninitialize ();
	return 0;
}
