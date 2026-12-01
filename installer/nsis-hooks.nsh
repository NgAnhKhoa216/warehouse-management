; Tauri NSIS installer hooks for Quan Ly Kho.
; The PostgreSQL service is installed/repaired after the files are copied, and on
; uninstall the data is only deleted when the user explicitly says so (never in silent mode,
; which is also how updates run).

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Cài đặt / kiểm tra cơ sở dữ liệu PostgreSQL..."
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\scripts\setup-postgres.ps1" -PgSource "$INSTDIR\pgsql"'
  Pop $0
  ${If} $0 != 0
    IfSilent +2
    MessageBox MB_ICONEXCLAMATION|MB_OK "Không cài đặt được cơ sở dữ liệu (mã lỗi $0).$\r$\nXem nhật ký: C:\ProgramData\WarehouseManagement\logs\setup-postgres.log$\r$\nBạn có thể chạy lại bước này từ màn hình đầu tiên của ứng dụng."
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Silent uninstall (used by updates): keep the service and all data.
  IfSilent wms_skip
  MessageBox MB_ICONQUESTION|MB_YESNO|MB_DEFBUTTON2 "Xoá luôn TOÀN BỘ dữ liệu kho (cơ sở dữ liệu và cấu hình)?$\r$\n$\r$\nChọn 'No' để giữ lại dữ liệu cho lần cài đặt sau (khuyến nghị).$\r$\nCác file sao lưu trong C:\ProgramData\WarehouseManagement\backups luôn được giữ lại." IDYES wms_remove
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\scripts\uninstall-postgres.ps1"'
  Pop $0
  Goto wms_skip
  wms_remove:
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\scripts\uninstall-postgres.ps1" -RemoveData'
  Pop $0
  wms_skip:
!macroend
