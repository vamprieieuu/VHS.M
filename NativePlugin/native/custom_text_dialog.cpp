// Small native Windows text-entry dialog used by the VHS.M "Custom Text" button.
#define NOMINMAX
#include <windows.h>
#pragma comment(lib, "user32.lib")
#include <algorithm>
#include <string>

namespace {
constexpr int kEditId = 4101;
constexpr int kOkId = 4102;
constexpr int kCancelId = 4103;

struct PromptContext {
    HWND edit = nullptr;
    const char* initial = nullptr;
    char* output = nullptr;
    int capacity = 0;
    bool accepted = false;
};

LRESULT CALLBACK prompt_window_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam) {
    PromptContext* context = reinterpret_cast<PromptContext*>(
        GetWindowLongPtrW(window, GWLP_USERDATA));

    if (message == WM_NCCREATE) {
        const auto* create = reinterpret_cast<const CREATESTRUCTW*>(lparam);
        context = static_cast<PromptContext*>(create->lpCreateParams);
        SetWindowLongPtrW(window, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(context));
    }

    if (!context) return DefWindowProcW(window, message, wparam, lparam);

    switch (message) {
    case WM_CREATE: {
        CreateWindowExW(0, L"STATIC", L"Enter the text shown by the VCR OSD:",
            WS_CHILD | WS_VISIBLE, 16, 14, 380, 20, window, nullptr,
            GetModuleHandleW(nullptr), nullptr);

        std::wstring initial;
        if (context->initial) {
            for (const unsigned char* p = reinterpret_cast<const unsigned char*>(context->initial);
                 *p; ++p) {
                if (*p >= 32 && *p <= 126) initial.push_back(static_cast<wchar_t>(*p));
            }
        }
        context->edit = CreateWindowExW(WS_EX_CLIENTEDGE, L"EDIT", initial.c_str(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_LEFT | ES_AUTOHSCROLL,
            16, 40, 388, 28, window, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kEditId)),
            GetModuleHandleW(nullptr), nullptr);

        CreateWindowExW(0, L"BUTTON", L"OK",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON,
            248, 82, 74, 28, window, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kOkId)),
            GetModuleHandleW(nullptr), nullptr);
        CreateWindowExW(0, L"BUTTON", L"Cancel",
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON,
            330, 82, 74, 28, window, reinterpret_cast<HMENU>(static_cast<INT_PTR>(kCancelId)),
            GetModuleHandleW(nullptr), nullptr);
        return 0;
    }
    case WM_COMMAND:
        switch (LOWORD(wparam)) {
        case kOkId: {
            if (context->edit && context->output && context->capacity > 0) {
                wchar_t text[512] = {};
                GetWindowTextW(context->edit, text, 512);
                int out = 0;
                for (const wchar_t* p = text; *p && out < context->capacity - 1 && out < 96; ++p) {
                    if (*p >= 32 && *p <= 126) context->output[out++] = static_cast<char>(*p);
                }
                context->output[out] = '\0';
            }
            context->accepted = true;
            DestroyWindow(window);
            return 0;
        }
        case kCancelId:
            DestroyWindow(window);
            return 0;
        default:
            break;
        }
        break;
    case WM_CLOSE:
        DestroyWindow(window);
        return 0;
    default:
        break;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}
}

extern "C" int vhs_native_prompt_custom_text(const char* initial, char* output, int capacity) {
    if (!output || capacity < 1) return -1;
    output[0] = '\0';

    static const wchar_t kClassName[] = L"VHS_M_Custom_Text_Entry";
    static ATOM window_class = 0;
    if (!window_class) {
        WNDCLASSEXW cls = {};
        cls.cbSize = sizeof(cls);
        cls.lpfnWndProc = prompt_window_proc;
        cls.hInstance = GetModuleHandleW(nullptr);
        cls.hCursor = LoadCursorW(nullptr, MAKEINTRESOURCEW(32512));
        cls.hbrBackground = reinterpret_cast<HBRUSH>(static_cast<INT_PTR>(COLOR_BTNFACE + 1));
        cls.lpszClassName = kClassName;
        window_class = RegisterClassExW(&cls);
        if (!window_class && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return -1;
    }

    PromptContext context;
    context.initial = initial;
    context.output = output;
    context.capacity = capacity;
    HWND owner = GetForegroundWindow();
    const bool restore_owner = owner && IsWindowEnabled(owner);
    if (restore_owner) EnableWindow(owner, FALSE);

    HWND window = CreateWindowExW(
        WS_EX_DLGMODALFRAME | WS_EX_TOPMOST | WS_EX_CONTROLPARENT,
        kClassName, L"VHS.M - Custom Text",
        WS_CAPTION | WS_SYSMENU | WS_POPUP,
        CW_USEDEFAULT, CW_USEDEFAULT, 430, 158,
        owner, nullptr, GetModuleHandleW(nullptr), &context);
    if (!window) {
        if (restore_owner) EnableWindow(owner, TRUE);
        return -1;
    }

    RECT bounds = {};
    if (owner && GetWindowRect(owner, &bounds)) {
        const int x = bounds.left + ((bounds.right - bounds.left) - 430) / 2;
        const int y = bounds.top + ((bounds.bottom - bounds.top) - 158) / 2;
        SetWindowPos(window, HWND_TOPMOST, x, y, 430, 158, SWP_SHOWWINDOW);
    } else {
        ShowWindow(window, SW_SHOW);
    }
    UpdateWindow(window);
    if (context.edit) {
        SetFocus(context.edit);
        SendMessageW(context.edit, EM_SETSEL, 0, -1);
    }

    MSG message = {};
    while (IsWindow(window)) {
        const BOOL result = GetMessageW(&message, nullptr, 0, 0);
        if (result <= 0) {
            if (result == 0) PostQuitMessage(static_cast<int>(message.wParam));
            break;
        }
        if (!IsDialogMessageW(window, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    if (restore_owner) {
        EnableWindow(owner, TRUE);
        SetForegroundWindow(owner);
    }
    return context.accepted ? 1 : 0;
}
