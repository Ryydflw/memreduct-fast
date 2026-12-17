// Mem Reduct Fast, modified 2026-12-17.
// Memory operations derived from Mem Reduct (c) 2011-2025 Henry++.
// SPDX-License-Identifier: GPL-3.0-only
#include "cleanup.h"

const CLEANUP_REGION cleanup_regions[] =
{
	{REDUCT_WORKING_SET, IDS_REGION_WORKINGSET},
	{REDUCT_SYSTEM_FILE_CACHE, IDS_REGION_SYSTEMFILECACHE},
	{REDUCT_MODIFIED_LIST, IDS_REGION_MODIFIEDLIST},
	{REDUCT_STANDBY_LIST, IDS_REGION_STANDBYLIST},
	{REDUCT_STANDBY_PRIORITY0_LIST, IDS_REGION_STANDBYLISTPRIORITY0},
	{REDUCT_MODIFIED_FILE_CACHE, IDS_REGION_MODIFIEDFILECACHE},
	{REDUCT_REGISTRY_CACHE, IDS_REGION_REGISTRYCACHE},
	{REDUCT_COMBINE_MEMORY_LISTS, IDS_REGION_COMBINEMEMORYLISTS}
};

ULONG _app_cleanup_mask (ULONG mask, BOOLEAN automatic, BOOLEAN allow_standby)
{
	mask &= REDUCT_MASK_ALL;

	if (automatic && !allow_standby)
		mask &= ~REDUCT_MASK_FREEZES;

	if (_r_sys_isosversionlower (WINDOWS_8_1))
		mask &= ~REDUCT_REGISTRY_CACHE;

	if (_r_sys_isosversionlower (WINDOWS_10))
		mask &= ~REDUCT_COMBINE_MEMORY_LISTS;

	// A full standby purge already includes priority zero.
	if (mask & REDUCT_STANDBY_LIST)
		mask &= ~REDUCT_STANDBY_PRIORITY0_LIST;

	return mask;
}

static BOOLEAN _app_should_stop (PCLEANUP_JOB job)
{
	return InterlockedCompareExchange (&job->stop, 0, 0) != 0;
}

// The public routine SDK lacks the 3.5.2 mount manager helper.
static DWORD _app_flushvolumecache (PCLEANUP_JOB job)
{
	WCHAR volume[MAX_PATH];
	HANDLE search, file;
	DWORD error = ERROR_SUCCESS, last_error;
	UINT type;
	SIZE_T length;
	BOOLEAN found = FALSE;

	search = FindFirstVolumeW (volume, RTL_NUMBER_OF (volume));

	if (search == INVALID_HANDLE_VALUE)
		return GetLastError ();

	do
	{
		if (_app_should_stop (job))
		{
			FindVolumeClose (search);
			return ERROR_CANCELLED;
		}

		type = GetDriveTypeW (volume);

		if (type != DRIVE_FIXED && type != DRIVE_REMOVABLE)
			continue;

		length = wcslen (volume);

		if (!length || volume[length - 1] != L'\\')
			continue;

		// A volume handle must be opened without the final backslash.
		volume[length - 1] = UNICODE_NULL;
		found = TRUE;

		file = CreateFileW (volume, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL);

		if (file == INVALID_HANDLE_VALUE)
		{
			if (!error)
				error = GetLastError ();

			continue;
		}

		if (!FlushFileBuffers (file) && !error)
			error = GetLastError ();

		CloseHandle (file);
	}
	while (FindNextVolumeW (search, volume, RTL_NUMBER_OF (volume)));

	last_error = GetLastError ();
	FindVolumeClose (search);

	if (last_error != ERROR_NO_MORE_FILES && !error)
		return last_error;

	return found ? error : ERROR_NOT_FOUND;
}

// Return the original error code (NTSTATUS or, for volumes, Win32).
static ULONG _app_cleanup_region (PCLEANUP_JOB job, ULONG region)
{
	MEMORY_COMBINE_INFORMATION_EX combine = {0};
	SYSTEM_FILECACHE_INFORMATION cache = {0};
	SYSTEM_MEMORY_LIST_COMMAND command;
	NTSTATUS status;

	switch (region)
	{
		case REDUCT_WORKING_SET:
			command = MemoryEmptyWorkingSets;
			break;

		case REDUCT_MODIFIED_LIST:
			command = MemoryFlushModifiedList;
			break;

		case REDUCT_STANDBY_LIST:
			command = MemoryPurgeStandbyList;
			break;

		case REDUCT_STANDBY_PRIORITY0_LIST:
			command = MemoryPurgeLowPriorityStandbyList;
			break;

		case REDUCT_SYSTEM_FILE_CACHE:
			cache.MinimumWorkingSet = MAXSIZE_T;
			cache.MaximumWorkingSet = MAXSIZE_T;
			status = NtSetSystemInformation (SystemFileCacheInformationEx, &cache, sizeof (cache));
			return NT_SUCCESS (status) ? 0 : (ULONG)status;

		case REDUCT_MODIFIED_FILE_CACHE:
			return _app_flushvolumecache (job);

		case REDUCT_REGISTRY_CACHE:
			status = NtSetSystemInformation (SystemRegistryReconciliationInformation, NULL, 0);
			return NT_SUCCESS (status) ? 0 : (ULONG)status;

		case REDUCT_COMBINE_MEMORY_LISTS:
			status = NtSetSystemInformation (SystemCombinePhysicalMemoryInformation, &combine, sizeof (combine));
			return NT_SUCCESS (status) ? 0 : (ULONG)status;

		default:
			return ERROR_INVALID_PARAMETER;
	}

	status = NtSetSystemInformation (SystemMemoryListInformation, &command, sizeof (command));
	return NT_SUCCESS (status) ? 0 : (ULONG)status;
}

VOID _app_cleanup_run (PCLEANUP_JOB job)
{
	MEMORYSTATUSEX before = {sizeof (MEMORYSTATUSEX)};
	MEMORYSTATUSEX after = {sizeof (MEMORYSTATUSEX)};
	ULONG region;
	LARGE_INTEGER frequency, start, end;

	QueryPerformanceFrequency (&frequency);
	QueryPerformanceCounter (&start);

	// No HWND, locale pointers, configuration access or notifications here.
	job->measured = GlobalMemoryStatusEx (&before) != FALSE;

	for (ULONG i = 0; i < RTL_NUMBER_OF (cleanup_regions); i++)
	{
		region = cleanup_regions[i].mask;

		if (!(job->mask & region))
			continue;

		if (_app_should_stop (job))
			return;

		InterlockedIncrement (&job->stage);
		job->errors[i] = _app_cleanup_region (job, region);

		if (job->errors[i])
			job->failed |= region;
		else
			job->succeeded |= region;
	}

	job->measured = job->measured && GlobalMemoryStatusEx (&after);

	if (job->measured && after.ullAvailPhys > before.ullAvailPhys)
		job->released = after.ullAvailPhys - before.ullAvailPhys;

	QueryPerformanceCounter (&end);
	job->elapsed_ms = (ULONG)((end.QuadPart - start.QuadPart) * 1000.0 / frequency.QuadPart + 0.5);
}

unsigned __stdcall _app_cleanup_thread (PVOID context)
{
	SetThreadPriority (GetCurrentThread (), THREAD_PRIORITY_BELOW_NORMAL);
	_app_cleanup_run (context);
	return 0;
}
