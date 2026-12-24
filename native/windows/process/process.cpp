#include <windows.h>
#include <winternl.h>

#include "cmdk_native.h"

namespace {

using QueryFn = NTSTATUS(NTAPI*)(HANDLE, PROCESSINFOCLASS, PVOID, ULONG, PULONG);

class Handle {
public:
    explicit Handle(HANDLE h) noexcept : h_(h) {}
    ~Handle() { if (h_) CloseHandle(h_); }
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    explicit operator bool() const noexcept { return h_ != nullptr; }
    HANDLE get() const noexcept { return h_; }
private:
    HANDLE h_;
};

// Układ początku PROCESS_BASIC_INFORMATION; winternl.h ukrywa PID rodzica.
struct BasicInfo {
    NTSTATUS exit_status;
    PVOID peb;
    ULONG_PTR affinity;
    LONG priority;
    ULONG_PTR pid;
    ULONG_PTR parent_pid;
};

bool query_basic(HANDLE process, BasicInfo& out) noexcept {
    const auto query = reinterpret_cast<QueryFn>(reinterpret_cast<void*>(
        GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationProcess")));
    return query && query(process, ProcessBasicInformation, &out, sizeof(out), nullptr) >= 0;
}

template <typename T>
bool read_at(HANDLE process, ULONG_PTR address, T& out) noexcept {
    SIZE_T got = 0;
    return ReadProcessMemory(process, reinterpret_cast<LPCVOID>(address), &out, sizeof(T), &got) && got == sizeof(T);
}

// Przesunięcia dla procesów 64-bitowych, stałe od Windows Vista.
constexpr ULONG_PTR kPebParams = 0x20;
constexpr ULONG_PTR kParamsCurrentDirectory = 0x38;

}  // namespace

extern "C" int32_t cmdk_process_cwd(uint32_t pid, wchar_t* buffer, uint32_t capacity) noexcept {
    if (!buffer || capacity == 0 || sizeof(void*) != 8) return -1;
    const Handle process(OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid));
    if (!process) return -1;

    BasicInfo info{};
    if (!query_basic(process.get(), info) || !info.peb) return -1;

    ULONG_PTR params = 0;
    if (!read_at(process.get(), reinterpret_cast<ULONG_PTR>(info.peb) + kPebParams, params) || !params) return -1;

    UNICODE_STRING dir{};
    if (!read_at(process.get(), params + kParamsCurrentDirectory, dir) || !dir.Buffer) return -1;

    const uint32_t chars = dir.Length / sizeof(wchar_t);
    if (chars == 0 || chars > capacity) return -1;
    SIZE_T got = 0;
    if (!ReadProcessMemory(process.get(), dir.Buffer, buffer, dir.Length, &got) || got != dir.Length) return -1;
    return static_cast<int32_t>(chars);
}

extern "C" uint32_t cmdk_process_parent(uint32_t pid) noexcept {
    const Handle process(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid));
    BasicInfo info{};
    if (!process || !query_basic(process.get(), info)) return 0;
    return static_cast<uint32_t>(info.parent_pid);
}
