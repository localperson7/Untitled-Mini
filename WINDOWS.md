# Untitled Mini on Windows (development build)

Windows x86_64 support is under development. Windows 10/11, Windows Terminal,
PowerShell and Command Prompt have not been validated on a native Windows host.
A cross-compiled executable, if provided, is not proof of runtime compatibility.

To run a genuine Windows build, extract its archive to a user-writable folder,
open Windows Terminal, PowerShell or Command Prompt in that folder, and run
`./nexus-mini.exe` in PowerShell or `nexus-mini.exe` in Command Prompt. No
administrator rights are needed by Untitled Mini for ordinary operation. Configure
launchers and local Ollama URL in `%APPDATA%\nexus-mini\config.toml` (see
`config.example.toml`). Logs and setup state are stored in the same directory.

The launcher searches a small set of known Windows executable locations for
Edge, Chrome, Firefox, Steam, VLC, 7-Zip, Explorer and Notepad, plus Windows
Terminal on PATH. It does not enumerate Start Menu shortcuts, registry entries,
Microsoft Store apps or every installed application. Executables with spaces
and Unicode in their paths are passed directly to Windows process creation.
Additional `.exe` and `.com` launchers can be configured with a `program` and
separate `args`. Batch scripts are intentionally not supported by the Windows
launcher. All launches require the existing confirmation.

Ollama is optional and is neither included nor installed automatically. On
first run, the AI wizard can be skipped; open it later with F2 while not typing.
Follow https://docs.ollama.com/windows to install Ollama separately. Confirm
that the local service is trusted before use; model downloads require explicit
confirmation. Model storage space cannot be checked reliably by Untitled Mini.

The project manifest declares MIT, but this source snapshot does not contain an
authoritative license file or copyright notice. Those and dependency notices
must be supplied and reviewed before public distribution.
