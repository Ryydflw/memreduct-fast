// Mem Reduct Fast stable-release check; call these functions only on the window thread.
#pragma once

#define UPDATE_TIMER_ID 1339
#define UPDATE_AUTO_SETTING L"CheckForUpdatesOnLaunch"

VOID UpdateOnVisible (HWND hwnd);
VOID UpdateCheck (HWND hwnd, BOOL manual);
VOID UpdatePoll (HWND hwnd);
VOID UpdateStop (HWND hwnd);
