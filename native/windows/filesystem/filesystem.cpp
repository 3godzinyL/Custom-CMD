#include <windows.h>

#include "cmdk_native.h"

#ifndef IO_REPARSE_TAG_APPEXECLINK
#define IO_REPARSE_TAG_APPEXECLINK 0x8000001BL
#endif

extern "C" int32_t cmdk_is_app_exec_alias(const wchar_t* path) noexcept {
    if (!path) return 0;
    WIN32_FIND_DATAW data{};
    const HANDLE find = FindFirstFileW(path, &data);
    if (find == INVALID_HANDLE_VALUE) return 0;
    FindClose(find);
    // Dla punktów ponownej analizy dwReserved0 zawiera znacznik (tag).
    return (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) && data.dwReserved0 == IO_REPARSE_TAG_APPEXECLINK;
}
