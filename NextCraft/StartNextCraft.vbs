' NextCraft Launcher — silent starter, no console window at all.
Dim fso, shell, dir, exe
Set fso = CreateObject("Scripting.FileSystemObject")
dir = fso.GetParentFolderName(WScript.ScriptFullName)
exe = dir & "\launcher\src-tauri\target\release\nextcraft-launcher.exe"
If Not fso.FileExists(exe) Then
    exe = dir & "\launcher\src-tauri\target\debug\nextcraft-launcher.exe"
End If
If fso.FileExists(exe) Then
    Set shell = CreateObject("WScript.Shell")
    shell.Run """" & exe & """", 1, False
Else
    MsgBox "Launcher executable not found. Build it first with build-launcher.ps1", vbExclamation, "NextCraft Launcher"
End If
