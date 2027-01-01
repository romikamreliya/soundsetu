#ifndef RUNNER_TRAY_H_
#define RUNNER_TRAY_H_

#include <windows.h>

#include <shellapi.h>

// The icon in the notification area. Closing the window only hides it while a
// phone is connected, so sound goes on in the background.
class Tray {
 public:
  // Sent by a second start of the app: show the window of the first one.
  static constexpr UINT kShowMessage = WM_APP + 2;
  static constexpr UINT kQuitMessage = WM_APP + 3;

  void Add(HWND window);
  void Remove();

  // Returns true if the message was handled here.
  bool HandleMessage(UINT message, WPARAM wparam, LPARAM lparam);

  // Say goodbye to the phone and give the PC its sound back.
  static void EndEngine();

 private:
  void Fill(NOTIFYICONDATAW* data) const;
  void Update();
  void UseShortcut(bool on);
  void Tell(const wchar_t* title, const wchar_t* text);
  void ShowWindowAgain();
  void ShowMenu();

  HWND window_ = nullptr;
  UINT taskbar_created_ = 0;
  int shown_ = -1;
  bool explained_ = false;
  bool quitting_ = false;
  // Ctrl+Alt+M belongs to us.
  bool shortcut_ = false;
};

#endif  // RUNNER_TRAY_H_
