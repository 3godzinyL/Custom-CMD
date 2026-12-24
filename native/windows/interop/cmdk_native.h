// Stabilny interfejs C ABI. Tylko typy proste, bufory należą do wywołującego.
#pragma once
#include <cstdint>

extern "C" {

// Katalog roboczy procesu (odczyt z PEB). Zwraca liczbę znaków UTF-16 albo -1.
int32_t cmdk_process_cwd(uint32_t pid, wchar_t* buffer, uint32_t capacity) noexcept;

// PID procesu nadrzędnego albo 0, gdy nie da się go ustalić.
uint32_t cmdk_process_parent(uint32_t pid) noexcept;

// 1, gdy plik jest aliasem uruchamiania ze Sklepu Microsoft (WindowsApps), inaczej 0.
int32_t cmdk_is_app_exec_alias(const wchar_t* path) noexcept;
}
