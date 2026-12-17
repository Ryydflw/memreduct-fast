// Mem Reduct Fast, modified 2026-12-17. Based on Mem Reduct by Henry++.
// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include "main.h"

// Titles are resource identifiers. Only the UI thread resolves translations.
typedef struct _CLEANUP_REGION
{
	ULONG mask;
	UINT title;
} CLEANUP_REGION;

extern const CLEANUP_REGION cleanup_regions[8];

typedef struct _CLEANUP_JOB
{
	ULONG mask;           // Immutable after the thread starts.
	volatile LONG stop;   // UI requests cancellation between system calls.
	volatile LONG stage;  // Worker publishes a one-based progress counter.

	// Results are read only after the thread handle is signalled.
	ULONG succeeded;
	ULONG failed;
	ULONG errors[8];
	ULONG64 released;
	ULONG elapsed_ms;
	BOOLEAN measured;
} CLEANUP_JOB, *PCLEANUP_JOB;

ULONG _app_cleanup_mask (ULONG mask, BOOLEAN automatic, BOOLEAN allow_standby);
VOID _app_cleanup_run (PCLEANUP_JOB job);
unsigned __stdcall _app_cleanup_thread (PVOID context);
