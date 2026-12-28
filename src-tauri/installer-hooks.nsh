; Gancho do instalador do Rumvex.
;
; Remove uma instalação antiga do NetPilot (nome anterior do app), se houver, para a pessoa
; não ficar com os dois apps. É **melhor esforço**: roda DEPOIS de instalar o Rumvex e qualquer
; erro é ignorado, de modo que isto nunca compromete a instalação do Rumvex. Não apaga os dados
; do usuário (pasta dev.netpilot.app): a migração já os trouxe e eles ficam como backup.
;
; Estratégia robusta e independente do nome da chave: procura no registro de desinstalação do
; Windows uma entrada cujo DisplayName seja "NetPilot" e executa o desinstalador silencioso dela.

!include LogicLib.nsh

!macro RemoveNetPilotFrom ROOT
  Push $0 ; índice de enumeração
  Push $1 ; nome da subchave
  Push $2 ; caminho base
  Push $3 ; display name / comando de desinstalação
  StrCpy $0 0
  StrCpy $2 "Software\Microsoft\Windows\CurrentVersion\Uninstall"
  ${Do}
    EnumRegKey $1 ${ROOT} "$2" $0
    ${If} $1 == ""
      ${ExitDo}
    ${EndIf}
    IntOp $0 $0 + 1
    ReadRegStr $3 ${ROOT} "$2\$1" "DisplayName"
    ${If} $3 == "NetPilot"
      ReadRegStr $3 ${ROOT} "$2\$1" "QuietUninstallString"
      ${If} $3 == ""
        ReadRegStr $3 ${ROOT} "$2\$1" "UninstallString"
        ${If} $3 != ""
          StrCpy $3 '$3 /S'
        ${EndIf}
      ${EndIf}
      ${If} $3 != ""
        ClearErrors
        ExecWait '$3'
      ${EndIf}
      ${ExitDo}
    ${EndIf}
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Pelo botão de atualizar (/UPDATE) o Tauri não cria atalhos. Vindo do NetPilot ainda não há
  ; nenhum do Rumvex, e os do NetPilot somem abaixo: sem isto o app fica instalado e "invisível".
  ${If} $NoShortcutMode <> 1
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} ${FileExists} "$DESKTOP\NetPilot.lnk"
    ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; HKCU (instalação por usuário, como o NetPilot era) não sofre redireção WOW64: uma passada basta.
  SetRegView 64
  !insertmacro RemoveNetPilotFrom HKCU
  !insertmacro RemoveNetPilotFrom HKLM
  SetRegView 32
  !insertmacro RemoveNetPilotFrom HKLM
  SetRegView lastused
!macroend
