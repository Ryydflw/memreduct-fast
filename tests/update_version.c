// Run: cc -std=c11 -Wall -Wextra -Werror -pedantic tests/update_version.c -o update-version-test
#include <assert.h>
#include "../src/update_version.h"

#define CHECK(location, current, expected) assert(update_compare_location (location, current) == expected)

int main (void)
{
	CHECK (UPDATE_TAG_URL L"v3.5.2.3", L"3.5.2.2", UPDATE_AVAILABLE);
	CHECK (UPDATE_TAG_URL L"v3.5.2.2", L"3.5.2.3", UPDATE_CURRENT);
	CHECK (UPDATE_TAG_URL L"v3.5.2.3", L"3.5.2.3", UPDATE_CURRENT);
	CHECK (UPDATE_TAG_PATH L"3.5.2.0", L"3.5.2", UPDATE_CURRENT);
	CHECK (UPDATE_TAG_PATH L"v3.5.10", L"3.5.9.65535", UPDATE_AVAILABLE);
	CHECK (UPDATE_TAG_PATH L"V3.5.9", L"3.5.10", UPDATE_CURRENT);
	CHECK (UPDATE_TAG_PATH L"v3.5.2-rc.1", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2?download=1", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2#fragment", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2/download", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2%2f", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2 ", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2.65536", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2.000000", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2.", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5..2", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2.1.1", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5", L"3.5.1", UPDATE_FAILED);
	CHECK (UPDATE_TAG_PATH L"v3.5.2", L"dev", UPDATE_FAILED);
	CHECK (L"http://github.com" UPDATE_TAG_PATH L"v3.5.2", L"3.5.1", UPDATE_FAILED);
	CHECK (L"https://github.com.attacker.invalid" UPDATE_TAG_PATH L"v3.5.2", L"3.5.1", UPDATE_FAILED);
	CHECK (L"https://github.com/elsewhere/memreduct-fast/releases/tag/v3.5.2", L"3.5.1", UPDATE_FAILED);
	CHECK (L"//github.com" UPDATE_TAG_PATH L"v3.5.2", L"3.5.1", UPDATE_FAILED);
	return 0;
}
