# Microsoft Store (MSIX) flavour

The Store build is the same app compiled with `--no-default-features`. That build has no self-updater (updates come from the Store), runs no other programs (Settings → Integrations edits config files only), and points AI tools at the `pointhand-mcp.exe` app execution alias.

- `scripts/msix/manifest.mjs` writes AppxManifest.xml. It includes the capabilities runFullTrust, graphicsCaptureProgrammatic, graphicsCaptureWithoutBorder, microphone and internetClient. With `--no-unvirtualized` left off, it also adds unvirtualizedResources with ExcludedDirectories for %APPDATA%\Claude. It sets the aliases `pointhand.exe` and `pointhand-mcp.exe`, and a "Start with Windows" startup task that is off by default.
- `scripts/msix/layout.mjs` lays out the package from the Store build, the voice bundle and the MCP bundle.
- `.github/workflows/store.yml` packs the MSIX and signs it with a throwaway test certificate. It then installs the package on the runner, checks that the alias answers an MCP handshake, and removes the package.

If certification rejects unvirtualizedResources, build with `--no-unvirtualized`. Connect then works for clients whose config file already exists (edits to existing files are real), and Copy config covers the rest.

## What the owner must provide before a Store submission

1. **A Partner Center developer account.** Individual registration is free. Reserve the name "PointHand".
2. **The package identity** from Partner Center → Product identity: `Package/Identity/Name`, `Package/Identity/Publisher` (CN=…) and the Package Family Name. Store them as repository secrets `MSIX_IDENTITY_NAME` and `MSIX_PUBLISHER`, and `MSIX_PUBLISHER_DISPLAY_NAME` if it differs from "ayzekhdawy".
3. **A privacy policy URL and a support contact** (email or issue tracker) for the listing, and for "Report a problem with an AI response". docs/privacy.md is the text to host.
4. **At submission time,** a demo API key or the Local profile for the certification testers. Give it privately in Partner Center and never commit it.
5. **The IARC age-rating questionnaire,** the live generative AI disclosure, and the restricted-capability justifications in Partner Center. Ready-to-paste text: store/listing/en-US.md, store/listing/tr-TR.md and store/certification-notes.md.

## For the direct download and winget (not the Store)

6. **A code-signing certificate:** either `WINDOWS_CERTIFICATE` (base64 .pfx) and `WINDOWS_CERTIFICATE_PASSWORD`, or Azure Trusted Signing with `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TRUSTED_SIGNING_ENDPOINT`, `AZURE_TRUSTED_SIGNING_ACCOUNT` and `AZURE_TRUSTED_SIGNING_PROFILE`. The Store's Win32 (EXE via URL) route needs this too.
7. **The updater key pair:** run `bunx tauri signer generate` and store `TAURI_UPDATER_PUBKEY`, `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` as secrets.
8. **The winget submission:** after you publish a release, submit the files in `winget-manifests.zip` to microsoft/winget-pkgs.
