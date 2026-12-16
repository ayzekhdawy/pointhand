; SPDX-License-Identifier: Apache-2.0
; PointHand installer hooks (Tauri NSIS bundle).
; Before files are removed, PointHand removes what it put outside its folder:
; its Credential Manager entries and its start-with-Windows task. Skipped when
; an update reinstalls (the uninstaller then runs with /UPDATE).
; The "Delete the application data" box on the uninstall page decides whether
; %APPDATA% (history, memory, tasks) is kept.

!macro NSIS_HOOK_PREUNINSTALL
  ClearErrors
  ${GetOptions} $CMDLINE "/UPDATE" $R9
  ${If} ${Errors}
    IfFileExists "$INSTDIR\${MAINBINARYNAME}.exe" 0 +2
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
  ${EndIf}
!macroend
