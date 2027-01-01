#include <flutter/dart_project.h>
#include <flutter/flutter_view_controller.h>
#include <windows.h>

#include "flutter_window.h"
#include "tray.h"
#include "utils.h"

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
                      _In_ wchar_t *command_line, _In_ int show_command) {
  // Attach to console when present (e.g., 'flutter run') or create a
  // new console when running with a debugger.
  if (!::AttachConsole(ATTACH_PARENT_PROCESS) && ::IsDebuggerPresent()) {
    CreateAndAttachConsole();
  }

  // A second start shows the window of the first one. The installer starts it with --quit
  // to end the first one in the right way, and waits for that.
  const bool quit = wcsstr(command_line, L"--quit") != nullptr;
  ::CreateMutexW(nullptr, FALSE, L"Local\\SoundSetu.SingleInstance");
  if (::GetLastError() == ERROR_ALREADY_EXISTS) {
    HWND first = ::FindWindowW(L"FLUTTER_RUNNER_WIN32_WINDOW", L"SoundSetu");
    if (first && quit) {
      DWORD id = 0;
      ::GetWindowThreadProcessId(first, &id);
      HANDLE process = ::OpenProcess(SYNCHRONIZE, FALSE, id);
      ::PostMessageW(first, Tray::kQuitMessage, 0, 0);
      if (process) {
        ::WaitForSingleObject(process, 15000);
        ::CloseHandle(process);
      }
    } else if (first) {
      ::AllowSetForegroundWindow(ASFW_ANY);
      ::PostMessageW(first, Tray::kShowMessage, 0, 0);
    }
    return EXIT_SUCCESS;
  }
  // The uninstaller, after --quit.
  if (wcsstr(command_line, L"--leave")) {
    HMODULE engine = ::LoadLibraryW(L"rust_lib_soundsetu.dll");
    auto leave = reinterpret_cast<void (*)()>(
        engine ? ::GetProcAddress(engine, "soundsetu_leave") : nullptr);
    if (leave) {
      leave();
    }
    return EXIT_SUCCESS;
  }
  if (quit) {
    return EXIT_SUCCESS;
  }

  // Initialize COM, so that it is available for use in the library and/or
  // plugins.
  ::CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

  flutter::DartProject project(L"data");

  std::vector<std::string> command_line_arguments =
      GetCommandLineArguments();

  project.set_dart_entrypoint_arguments(std::move(command_line_arguments));

  FlutterWindow window(project);
  Win32Window::Point origin(10, 10);
  Win32Window::Size size(1000, 680);
  if (!window.Create(L"SoundSetu", origin, size)) {
    return EXIT_FAILURE;
  }
  window.SetQuitOnClose(true);

  ::MSG msg;
  while (::GetMessage(&msg, nullptr, 0, 0)) {
    ::TranslateMessage(&msg);
    ::DispatchMessage(&msg);
  }

  ::CoUninitialize();
  return EXIT_SUCCESS;
}
