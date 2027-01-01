#include "tray.h"

#include "resource.h"

namespace {

constexpr UINT kTrayMessage = WM_APP + 1;
constexpr UINT_PTR kTimer = 1;
constexpr int kMuteShortcut = 1;
constexpr UINT kOpen = 1;
constexpr UINT kMute = 2;
constexpr UINT kDisconnect = 3;
constexpr UINT kQuit = 4;

// app/rust/src/native.rs
constexpr int kIdle = 0;
constexpr int kConnected = 2;
constexpr int kLost = 3;
constexpr int kMuted = 8;
constexpr int kMicOnPhone = 16;

// The engine is loaded by Dart, a moment after the window.
FARPROC Engine(const char* name) {
  HMODULE engine = GetModuleHandleW(L"rust_lib_soundsetu.dll");
  return engine ? GetProcAddress(engine, name) : nullptr;
}

int Status() {
  auto status = reinterpret_cast<int (*)()>(Engine("soundsetu_status"));
  return status ? status() : kIdle;
}

void Command(int what) {
  auto command = reinterpret_cast<void (*)(int)>(Engine("soundsetu_command"));
  if (command) {
    command(what);
  }
}

}  // namespace

void Tray::EndEngine() {
  auto quit = reinterpret_cast<void (*)()>(Engine("soundsetu_quit"));
  if (quit) {
    quit();
  }
}

void Tray::Fill(NOTIFYICONDATAW* data) const {
  *data = {};
  data->cbSize = sizeof(*data);
  data->hWnd = window_;
  data->uID = 1;
}

void Tray::Add(HWND window) {
  window_ = window;
  taskbar_created_ = RegisterWindowMessageW(L"TaskbarCreated");
  NOTIFYICONDATAW data;
  Fill(&data);
  data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
  data.uCallbackMessage = kTrayMessage;
  data.hIcon = static_cast<HICON>(LoadImageW(
      GetModuleHandleW(nullptr), MAKEINTRESOURCEW(IDI_APP_ICON), IMAGE_ICON,
      GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON),
      LR_SHARED));
  wcscpy_s(data.szTip, L"SoundSetu");
  Shell_NotifyIconW(NIM_ADD, &data);
  shown_ = -1;
  SetTimer(window_, kTimer, 1000, nullptr);
}

void Tray::Remove() {
  if (!window_) {
    return;
  }
  KillTimer(window_, kTimer);
  UseShortcut(false);
  NOTIFYICONDATAW data;
  Fill(&data);
  Shell_NotifyIconW(NIM_DELETE, &data);
  window_ = nullptr;
}

void Tray::Update() {
  const int status = Status();
  if (status == shown_) {
    return;
  }
  // other apps get the keys back when there is nothing to mute
  UseShortcut(status % 8 == kConnected && (status & kMicOnPhone));
  const bool now_lost = status % 8 == kLost && shown_ % 8 != kLost;
  shown_ = status;
  const wchar_t* text = L"SoundSetu: not connected";
  if (status % 8 == kConnected) {
    text = (status & kMicOnPhone) && (status & kMuted)
               ? L"SoundSetu: connected, mic muted"
               : L"SoundSetu: connected";
  } else if (status % 8 == kLost) {
    text = L"SoundSetu: connection lost";
  } else if (status % 8 != kIdle) {
    text = L"SoundSetu: connecting";
  }
  NOTIFYICONDATAW data;
  Fill(&data);
  data.uFlags = NIF_TIP;
  wcscpy_s(data.szTip, text);
  Shell_NotifyIconW(NIM_MODIFY, &data);
  if (now_lost && !IsWindowVisible(window_)) {
    Tell(L"Connection lost", L"No sound is being sent. Click to see why.");
  }
}

void Tray::UseShortcut(bool on) {
  if (on && !shortcut_) {
    // fails when another app has it; the button and the menu still work
    shortcut_ = RegisterHotKey(window_, kMuteShortcut,
                               MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'M');
  } else if (!on && shortcut_) {
    UnregisterHotKey(window_, kMuteShortcut);
    shortcut_ = false;
  }
}

void Tray::Tell(const wchar_t* title, const wchar_t* text) {
  NOTIFYICONDATAW data;
  Fill(&data);
  data.uFlags = NIF_INFO;
  data.dwInfoFlags = NIIF_NOSOUND;
  wcscpy_s(data.szInfoTitle, title);
  wcscpy_s(data.szInfo, text);
  Shell_NotifyIconW(NIM_MODIFY, &data);
}

void Tray::ShowWindowAgain() {
  ShowWindow(window_, IsIconic(window_) ? SW_RESTORE : SW_SHOW);
  SetForegroundWindow(window_);
}

void Tray::ShowMenu() {
  const int status = Status();
  HMENU menu = CreatePopupMenu();
  AppendMenuW(menu, MF_STRING, kOpen, L"Open SoundSetu");
  if (status % 8 == kConnected && (status & kMicOnPhone)) {
    AppendMenuW(menu, MF_STRING, kMute,
                (status & kMuted) ? L"Unmute mic" : L"Mute mic");
  }
  if (status % 8 != kIdle) {
    AppendMenuW(menu, MF_STRING, kDisconnect, L"Disconnect");
  }
  AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
  AppendMenuW(menu, MF_STRING, kQuit, L"Quit");
  SetMenuDefaultItem(menu, kOpen, FALSE);
  POINT at;
  GetCursorPos(&at);
  // without this the menu stays open when the user clicks somewhere else
  SetForegroundWindow(window_);
  const UINT chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                     at.x, at.y, 0, window_, nullptr);
  DestroyMenu(menu);
  switch (chosen) {
    case kOpen:
      ShowWindowAgain();
      break;
    case kMute:
      Command(1);
      break;
    case kDisconnect:
      Command(2);
      break;
    case kQuit:
      quitting_ = true;
      PostMessageW(window_, WM_CLOSE, 0, 0);
      break;
  }
}

bool Tray::HandleMessage(UINT message, WPARAM wparam, LPARAM lparam) {
  if (!window_) {
    return false;
  }
  if (message == taskbar_created_ && taskbar_created_ != 0) {
    // Explorer was restarted and lost all icons
    Add(window_);
    return true;
  }
  switch (message) {
    case kShowMessage:
      ShowWindowAgain();
      return true;
    case kQuitMessage:
      quitting_ = true;
      PostMessageW(window_, WM_CLOSE, 0, 0);
      return true;
    case kTrayMessage:
      if (lparam == WM_LBUTTONUP || lparam == NIN_BALLOONUSERCLICK) {
        ShowWindowAgain();
      } else if (lparam == WM_RBUTTONUP) {
        ShowMenu();
      }
      return true;
    case WM_HOTKEY: {
      const bool was_muted = Status() & kMuted;
      Command(1);
      if (GetForegroundWindow() != window_) {
        Tell(was_muted ? L"Microphone is on" : L"Microphone is muted",
             L"Ctrl + Alt + M changes it");
      }
      return true;
    }
    case WM_TIMER:
      if (wparam != kTimer) {
        return false;
      }
      Update();
      return true;
    case WM_CLOSE:
      if (quitting_ || Status() % 8 == kIdle) {
        return false;
      }
      ShowWindow(window_, SW_HIDE);
      if (!explained_) {
        explained_ = true;
        Tell(L"SoundSetu keeps running",
             L"Sound goes on. To stop it, right-click this icon.");
      }
      return true;
    case WM_ENDSESSION:
      if (wparam) {
        EndEngine();
      }
      return true;
  }
  return false;
}
