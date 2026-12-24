WacOS test build from your own copy (oifrenchfry/WacOS). For your PC only: the license does not allow
passing builds on.

INSTALL
1. Right-click the downloaded zip > Extract All. Keep the extracted folder.
2. Close all WacOS apps and let any file copy finish. Open Finder windows are closed for you.
3. Double-click INSTALL.cmd. If Windows warns, choose More info > Run anyway.
   WacOS closes, is replaced, and opens again.

GO BACK
Close WacOS apps, then double-click GO-BACK.cmd.

The steps are the same whether or not you installed an earlier test build. GO-BACK.cmd always returns
to the version you had before the first test build.

GOOD TO KNOW
- Your current version is copied to %LOCALAPPDATA%\Programs\WacOS-before-fork, and your settings to
  WacOS-before-fork-settings next to it.
- Software Update will say it cannot compare versions. That is on purpose: it cannot replace this build
  by itself. Choosing Update in WacOSSetup would still install the original project's release over it.
- If you use the experimental Mac sign-in screen (AuthUX), turn it off before installing.
- A processor test copy of WacOSShell.exe is replaced by this build. It includes the processor fix (pull request 7).
 
