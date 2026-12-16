# Notes for certification (Partner Center → Submission options → Notes for certification)

Paste the text below and add the demo key, which the owner provides privately at submission time.

---

PointHand is a desktop assistant that operates other Windows apps on the user's request (computer use). It needs these capabilities:

- **runFullTrust**: a Win32 desktop app (Tauri) that sends mouse and keyboard input through SendInput and reads UI Automation.
- **graphicsCaptureProgrammatic / graphicsCaptureWithoutBorder**: it captures the screen so the model can see the app it is operating. Frames stay in memory and are never saved.
- **microphone**: optional voice input (push-to-talk). Audio is processed in memory and never saved.
- Phones (optional): Settings → Phones can control an Android phone through Google's adb, only if the user has installed Android SDK Platform-Tools themselves. The Store edition downloads no programs and needs no extra capability; without adb the phone tools explain how to install it. Whole phone tasks (phone_task) use Manina only if the user installed it separately; it is not part of the package.
- **internetClient**: calls the AI provider the user chose, with the user's own key.
- **unvirtualizedResources** (excludes only %APPDATA%\Claude): when the user clicks Connect for Claude Desktop, PointHand adds its MCP server entry to Claude's real config file. Nothing else is written outside the package.

**How to test**
1. Launch PointHand. The first-run wizard opens.
2. On the "Think" step, choose "Cloud" and paste the demo key (provided below), or choose "Local" if Ollama is installed.
3. Skip the microphone step, or allow it.
4. Press Ctrl twice and type: "Open Notepad and type hello". PointHand opens Notepad and types.
5. Press Escape during a task: it stops immediately and releases any held keys.

**Safety:** PointHand refuses administrator (elevated) windows and password fields, and it never touches apps the user blocks in Settings → Allowed apps.

**Generative AI:** the app shows that AI can make mistakes, and users can report a problem with an AI response from Settings → About → Help.

**Updates:** the Store build has no self-updater; updates come only through the Store.

Demo key: _(the owner adds it here at submission; never commit it)_
