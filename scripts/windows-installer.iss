[Setup]
AppId=dev.s1code.app
AppName=s1code
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\s1code
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UninstallDisplayIcon={app}\s1code.exe
OutputBaseFilename=s1code-windows-x64-setup
WizardStyle=modern

[Files]
Source: "{#BundleDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\s1code"; Filename: "{app}\s1code.exe"; WorkingDir: "{app}"

[Registry]
Root: HKCU; Subkey: "Software\Classes\s1code"; ValueType: string; ValueName: ""; ValueData: "URL:s1code"
Root: HKCU; Subkey: "Software\Classes\s1code"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\s1code\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\s1code.exe"",0"
Root: HKCU; Subkey: "Software\Classes\s1code\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\s1code.exe"" ""%1"""

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Daemon, Handler: String;
  ResultCode, Attempts: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    Daemon := ExpandConstant('{app}\s1-daemon.exe');
    Exec(Daemon, 'stop', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Attempts := 0;
    while FileExists(Daemon) and (not DeleteFile(Daemon)) and (Attempts < 50) do
    begin
      Sleep(100);
      Attempts := Attempts + 1;
    end;
    if RegQueryStringValue(HKCU, 'Software\Classes\s1code\shell\open\command', '', Handler) then
      if CompareText(Handler, ExpandConstant('"{app}\s1code.exe" "%1"')) = 0 then
        RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\s1code');
  end;
end;
