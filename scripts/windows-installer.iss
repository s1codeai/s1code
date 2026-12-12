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
