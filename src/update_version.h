// Mem Reduct Fast: portable parser for the GitHub stable-release check.
#pragma once

#include <wchar.h>

#define UPDATE_REPO_PATH L"/Ryydflw/memreduct-fast"
#define UPDATE_LATEST_PATH UPDATE_REPO_PATH L"/releases/latest"
#define UPDATE_LATEST_URL L"https://github.com" UPDATE_LATEST_PATH
#define UPDATE_TAG_PATH UPDATE_REPO_PATH L"/releases/tag/"
#define UPDATE_TAG_URL L"https://github.com" UPDATE_TAG_PATH

enum update_result
{
	UPDATE_FAILED,
	UPDATE_CURRENT,
	UPDATE_AVAILABLE
};

static int update_parse_version (const wchar_t *text, unsigned int parts[4])
{
	unsigned int count = 0;

	if (*text == L'v' || *text == L'V')
		++text;

	do
	{
		unsigned int value = 0;
		unsigned int digits = 0;

		while (*text >= L'0' && *text <= L'9')
		{
			value = value * 10U + (unsigned int)(*text++ - L'0');

			// Match the four 16-bit Windows version resource components.
			if (++digits > 5 || value > 65535U)
				return 0;
		}

		if (!digits)
			return 0;

		parts[count++] = value;

		if (*text == L'\0')
			break;

		if (*text++ != L'.' || count == 4)
			return 0;

	} while (1);

	if (count < 3)
		return 0;

	while (count < 4)
		parts[count++] = 0;

	return 1;
}

static enum update_result update_compare_location (const wchar_t *location, const wchar_t *local_version)
{
	static const wchar_t absolute[] = UPDATE_TAG_URL;
	static const wchar_t relative[] = UPDATE_TAG_PATH;
	const wchar_t *tag;
	unsigned int current[4];
	unsigned int latest[4];

	// Never follow redirects or accept another origin, query, fragment or path suffix.
	if (wcsncmp (location, absolute, sizeof (absolute) / sizeof (absolute[0]) - 1) == 0)
		tag = location + sizeof (absolute) / sizeof (absolute[0]) - 1;
	else if (wcsncmp (location, relative, sizeof (relative) / sizeof (relative[0]) - 1) == 0)
		tag = location + sizeof (relative) / sizeof (relative[0]) - 1;
	else
		return UPDATE_FAILED;

	if (!update_parse_version (tag, latest) || !update_parse_version (local_version, current))
		return UPDATE_FAILED;

	for (unsigned int i = 0; i < 4; ++i)
	{
		if (latest[i] > current[i])
			return UPDATE_AVAILABLE;

		if (latest[i] < current[i])
			return UPDATE_CURRENT;
	}

	return UPDATE_CURRENT;
}
