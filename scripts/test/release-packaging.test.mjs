import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';

const ROOT = process.cwd();
const read = (rel) => readFileSync(path.join(ROOT, rel), 'utf8');

test('README logo uses GitHub raw URL and author is set to the-long-ride', () => {
  const readme = read('README.md');
  assert.match(
    readme,
    /https:\/\/raw\.githubusercontent\.com\/the-long-ride\/opendrive\/main\/docs\/assets\/opendrive-logo\.svg/,
  );

  const cargo = read('Cargo.toml');
  assert.match(cargo, /authors\s*=\s*\["the-long-ride"\]/);

  const workflow = read('.github/workflows/release.yml');
  const installer = read('scripts/windows/installer.nsi');
  assert.match(workflow, /build-installer\.ps1.*-VerifyUpgrade/);
  assert.match(workflow, /Maintainer:\s*the-long-ride/);
  assert.match(installer, /MUI_ICON "docs\\assets\\opendrive\.ico"/);
  assert.match(installer, /MUI_UNICON "docs\\assets\\opendrive\.ico"/);
  assert.match(workflow, /Icon=opendrive/);
  assert.match(workflow, /CFBundleIconFile/);
  assert.match(
    read('scripts/windows/build-installer.ps1'),
    /Copy-Item crates\/opendrive-app\/assets\/fonts\/OFL\.txt -Destination/,
  );
  assert.match(
    installer,
    /File \/oname=NotoSansCJK-OFL\.txt "crates\\opendrive-app\\assets\\fonts\\OFL\.txt"/,
  );
  assert.match(workflow, /AppIcon\.icns/);
  assert.doesNotMatch(workflow, /for sz in 16 32 64 /);
});

test('Linux AppImage packaging uses a verified local runtime', () => {
  const workflow = read('.github/workflows/release.yml');
  assert.match(workflow, /type2-runtime\/releases\/download\/\d+\/runtime-x86_64/);
  assert.match(workflow, /[a-f0-9]{64}  runtime-x86_64/);
  assert.match(workflow, /sha256sum -c[\s\S]*--runtime-file "\$APPIMAGE_TOOLS\/runtime-x86_64"/);
  assert.doesNotMatch(workflow, /AppImage\/[^\s]+\/download\/continuous\//);
});

test('Windows installer defaults to sign-in launch and makes the desktop shortcut opt-in', () => {
  const workflow = read('scripts/windows/installer.nsi');
  assert.match(workflow, /!insertmacro MUI_PAGE_DIRECTORY\s+Page custom InstallOptionsPage/);
  assert.doesNotMatch(workflow, /!insertmacro MUI_PAGE_COMPONENTS/);
  assert.match(
    workflow,
    /Section \/o "-Desktop shortcut" CreateDesktopShortcut\s+CreateShortCut "\$\{DESKTOP_ROOT\}\\OpenDrive\.lnk" "\$INSTDIR\\opendrive\.exe"\s+SectionEnd/,
  );
  assert.match(
    workflow,
    /Section "-Start at sign-in" StartAtSignIn\s+WriteRegStr HKCU "\$\{RUN_KEY\}" "OpenDrive" '\$\{START_COMMAND\}'\s+SectionEnd/,
  );
  for (const [checkbox, section] of [
    ['DesktopShortcutCheckbox', 'CreateDesktopShortcut'],
    ['StartAtSignInCheckbox', 'StartAtSignIn'],
  ]) {
    assert.ok(workflow.includes(`\${SectionIsSelected} \${${section}}`));
    assert.ok(workflow.includes(`\${NSD_Check} $${checkbox}`));
    assert.ok(workflow.includes(`\${NSD_OnClick} $${checkbox} SaveInstallOptions`));
    assert.ok(workflow.includes(`\${NSD_GetState} $${checkbox} $0`));
    assert.ok(workflow.includes(`!insertmacro SelectSection \${${section}}`));
    assert.ok(workflow.includes(`!insertmacro UnselectSection \${${section}}`));
  }
  assert.match(workflow, /!define RUN_KEY "Software\\Microsoft\\Windows\\CurrentVersion\\Run"/);
  assert.match(workflow, /!define START_COMMAND '"\$INSTDIR\\opendrive\.exe"'/);
  assert.match(
    workflow,
    /\$\{Unless\} \$\{SectionIsSelected\} \$\{StartAtSignIn\}\s+!insertmacro RemoveStartupForInstall\s+WriteRegDWORD HKCU "\$\{UNINSTALL_KEY\}" "\$\{STARTUP_PREFERENCE\}" 0\s+\$\{Else\}\s+WriteRegDWORD HKCU "\$\{UNINSTALL_KEY\}" "\$\{STARTUP_PREFERENCE\}" 1\s+\$\{EndUnless\}/,
  );
  assert.match(
    workflow,
    /Section "un\.-Uninstall"\s+SectionIn RO[\s\S]*?!insertmacro RemoveStartupForInstall/,
  );
  assert.match(
    workflow,
    /\$\{If\} \$0 == '\$\{START_COMMAND\}'\s+DeleteRegValue HKCU "\$\{RUN_KEY\}" "OpenDrive"/,
  );
  assert.match(
    workflow,
    /Function \.onInit[\s\S]*?!insertmacro UnselectSection \$\{StartAtSignIn\}/,
  );
});

test('Windows installer offers to open OpenDrive on the finish page by default', () => {
  const workflow = read('scripts/windows/installer.nsi');
  assert.match(workflow, /!define MUI_FINISHPAGE_RUN "\$INSTDIR\\opendrive\.exe"/);
  assert.match(workflow, /!insertmacro MUI_PAGE_INSTFILES\s+!insertmacro MUI_PAGE_FINISH/);
  assert.doesNotMatch(workflow, /MUI_FINISHPAGE_RUN_NOTCHECKED/);
});

test('Windows setup and the app share a saved preference and default to on when it is absent', () => {
  const workflow = read('scripts/windows/installer.nsi');
  assert.match(
    workflow,
    /Function \.onInit\s+ClearErrors\s+ReadRegDWORD \$R0 HKCU "\$\{UNINSTALL_KEY\}" "\$\{STARTUP_PREFERENCE\}"\s+\$\{IfNot\} \$\{Errors\}\s+\$\{AndIf\} \$R0 == 0\s+!insertmacro UnselectSection \$\{StartAtSignIn\}/,
  );
  const startup = read('crates/opendrive-platform/src/windows_startup.rs');
  assert.match(startup, /r"Software\\Microsoft\\Windows\\CurrentVersion\\Run"/);
  assert.match(startup, /const VALUE_NAME: &str = "OpenDrive"/);
  assert.match(startup, /once\(u16::from\(b'"'\)\)[\s\S]*?chain\(\[u16::from\(b'"'\), 0\]\)/);
});

test('Windows uninstall cleanup is opt-in and full cleanup takes precedence', () => {
  const workflow = read('scripts/windows/installer.nsi');
  assert.match(workflow, /^\s*UninstPage components\s*$/m);
  assert.match(workflow, /Section \/o "un\.Clear data" un\.ClearData/);
  assert.match(workflow, /Section \/o "un\.Clear all OpenDrive data" un\.ClearAll/);
  assert.match(
    workflow,
    /\$\{If\} \$\{SectionIsSelected\} \$\{un\.ClearAll\}\s+StrCpy \$1 "all"[\s\S]*?\$\{ElseIf\} \$\{SectionIsSelected\} \$\{un\.ClearData\}\s+StrCpy \$1 "common"/,
  );
  assert.match(workflow, /ExecWait .*--uninstall-cleanup \$1.* \$2/);
  assert.match(
    workflow,
    /\$\{If\} \$1 == "all"\s+SendMessage \$\{HWND_BROADCAST\} \$\{WM_SETTINGCHANGE\} 0 "STR:Environment"/,
  );
  assert.doesNotMatch(workflow, /DeleteRegValue HKCU "Environment"/);
  assert.doesNotMatch(workflow, /RMDir \/r "\$INSTDIR"/);
});

test('Windows installer closes only its installed process before replacing the executable', () => {
  const workflow = read('scripts/windows/installer.nsi');
  const stopCommand = workflow.indexOf('Stop-OpenDrive.ps1" -TargetPath "$INSTDIR\\opendrive.exe"');
  const executableCopy = workflow.indexOf('File /oname=opendrive.exe "${APP_BINARY}"');

  assert.match(
    workflow,
    /File \/oname=Stop-OpenDrive\.ps1 "scripts\\windows\\stop-opendrive\.ps1"/,
  );
  assert.match(
    workflow,
    /nsExec::ExecToLog \/TIMEOUT=8000 '"\$WINDIR\\Sysnative\\WindowsPowerShell\\v1\.0\\powershell\.exe" .* -File "\$PLUGINSDIR\\Stop-OpenDrive\.ps1" -TargetPath "\$INSTDIR\\opendrive\.exe"'/,
  );
  assert.doesNotMatch(workflow, /\$SYSDIR\\WindowsPowerShell/);
  assert.ok(stopCommand >= 0, 'installer must run the process shutdown script');
  assert.ok(executableCopy > stopCommand, 'installer must stop OpenDrive before copying');
  assert.match(
    workflow,
    /SetOverwrite try\s+File \/oname=opendrive\.exe "\$\{APP_BINARY\}"\s+SetOverwrite on/,
  );
  assert.match(workflow, /IfFileExists "\$INSTDIR\\opendrive\.exe" 0 copy_app/);
  assert.match(workflow, /DetailPrint "Closing the previous OpenDrive installation\.\.\."/);
  assert.match(
    workflow,
    /-CheckOnly'\s+Pop \$R0\s+StrCmp \$R0 "0" copy_app\s+StrCmp \$R0 "2" 0 wait_for_close/,
  );
  assert.match(
    workflow,
    /MessageBox MB_YESNOCANCEL[^\r\n]+ IDYES stop_installed IDNO wait_for_close/,
  );
  assert.match(
    workflow,
    /wait_for_close:\s+IfSilent cancel_upgrade\s+MessageBox MB_RETRYCANCEL[^\r\n]+ IDRETRY copy_app/,
  );
  assert.match(
    workflow,
    /IfErrors 0 app_copy_done\s+IfSilent cancel_upgrade\s+MessageBox MB_RETRYCANCEL[^\r\n]+ IDRETRY copy_app\s+cancel_upgrade:\s+SetErrorLevel 1\s+Quit/,
  );

  const stopScript = read('scripts/windows/stop-opendrive.ps1');
  assert.match(stopScript, /Get-Process\s+-Name ['"]opendrive['"]/);
  assert.doesNotMatch(stopScript, /Get-CimInstance/);
  assert.match(stopScript, /\$candidate\.Path/);
  assert.match(stopScript, /GetFullPath\(\$executablePath\)/);
  assert.match(stopScript, /GetFullPath\(\$TargetPath\)/);
  assert.match(stopScript, /StringComparison\]::OrdinalIgnoreCase/);
  assert.match(stopScript, /CloseMainWindow\(\)/);
  assert.match(stopScript, /\$grace\.ElapsedMilliseconds -lt 2000/);
  assert.match(stopScript, /\$process\.Kill\(\)/);
  assert.ok(
    stopScript.indexOf('CloseMainWindow()') < stopScript.indexOf('$process.Kill()'),
    'installer must request a graceful close before force stopping OpenDrive',
  );
  assert.doesNotMatch(stopScript, /Stop-Process\s+-Name/);
});

test(
  'Windows setup detects and stops only the exact installed OpenDrive process',
  { skip: process.platform !== 'win32' },
  async () => {
    const base = path.join(process.env.SystemRoot, 'System32');
    const root = mkdtempSync(path.join(tmpdir(), 'opendrive-upgrade-'));
    const children = [];
    const launch = async (name) => {
      const dir = path.join(root, name);
      mkdirSync(dir);
      const executable = path.join(dir, 'opendrive.exe');
      const powershell = path.join(base, 'WindowsPowerShell', 'v1.0', 'powershell.exe');
      copyFileSync(powershell, executable);
      const child = spawn(
        executable,
        ['-NoLogo', '-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 30'],
        {
          stdio: 'ignore',
          windowsHide: true,
        },
      );
      children.push(child);
      await once(child, 'spawn');
      return { executable, child };
    };
    const command = (executable, ...flags) => {
      const shell = path.join(base, 'WindowsPowerShell', 'v1.0', 'powershell.exe');
      const args = [
        '-NoLogo',
        '-NoProfile',
        '-NonInteractive',
        '-ExecutionPolicy',
        'Bypass',
        '-File',
        path.join(ROOT, 'scripts/windows/stop-opendrive.ps1'),
        '-TargetPath',
        executable,
        ...flags,
      ];
      const result = spawnSync(shell, args, {
        encoding: 'utf8',
        timeout: 10000,
        windowsHide: true,
      });
      assert.ifError(result.error);
      return result;
    };

    try {
      const prior = await launch('installed');
      const portable = await launch('portable');
      assert.equal(command(prior.executable, '-CheckOnly').status, 2);
      assert.equal(process.kill(prior.child.pid, 0), true, 'checking must leave the app running');
      const stopped = command(prior.executable);
      assert.equal(stopped.status, 0, stopped.stderr);
      assert.equal(command(prior.executable, '-CheckOnly').status, 0);
      assert.equal(command(portable.executable, '-CheckOnly').status, 2);
      const closed =
        portable.child.exitCode === null && portable.child.signalCode === null
          ? once(portable.child, 'exit')
          : Promise.resolve();
      portable.child.kill();
      await closed;
      assert.equal(
        command(portable.executable, '-CheckOnly').status,
        0,
        'manual close clears the check',
      );
    } finally {
      for (const child of children) {
        if (child.exitCode === null && child.signalCode === null && child.pid) {
          const closed = once(child, 'exit');
          child.kill();
          await closed;
        }
      }
      rmSync(root, { recursive: true, force: true, maxRetries: 3 });
    }
  },
);

test('Windows installer registers a removable per-user entry in Installed apps', () => {
  const workflow = read('scripts/windows/installer.nsi');
  assert.match(
    workflow,
    /!define UNINSTALL_KEY "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OpenDrive"/,
  );
  assert.match(workflow, /InstallDirRegKey HKCU "\$\{UNINSTALL_KEY\}" "InstallLocation"/);
  assert.match(
    workflow,
    /SectionGetSize \$\{InstallApp\} \$R0\s+WriteRegDWORD HKCU "\$\{UNINSTALL_KEY\}" "EstimatedSize" \$R0/,
  );
  assert.match(
    workflow,
    /WriteUninstaller "\$INSTDIR\\Uninstall\.exe"\s+WriteRegStr HKCU "\$\{UNINSTALL_KEY\}" "DisplayName" "\$\{APPNAME\}"/,
  );
  assert.match(
    workflow,
    /WriteRegStr HKCU "\$\{UNINSTALL_KEY\}" "UninstallString" '"\$INSTDIR\\Uninstall\.exe"'/,
  );
  assert.match(
    workflow,
    /ExecWait .*--uninstall-cleanup[\s\S]*?Delete "\$INSTDIR\\Uninstall\.exe"[\s\S]*?DeleteRegKey HKCU "\$\{UNINSTALL_KEY\}"/,
  );
  assert.match(
    workflow,
    /\$\{If\} \$1 == "none"\s+\$\{AndIfNot\} \$\{FileExists\} "\$INSTDIR\\opendrive\.exe"\s+Goto uninstall_files/,
  );
});

test('generated ICO and PNG logo assets exist with valid headers', () => {
  const ico = readFileSync(path.join(ROOT, 'docs/assets/opendrive.ico'));
  assert.equal(ico[0], 0);
  assert.equal(ico[1], 0);
  assert.equal(ico[2], 1);
  assert.equal(ico[3], 0);
  assert.equal(ico.readUInt16LE(4), 6);

  const png = readFileSync(path.join(ROOT, 'docs/assets/opendrive-logo.png'));
  assert.deepEqual([...png.subarray(0, 4)], [0x89, 0x50, 0x4e, 0x47]);
});

test('bundled CJK font and its OFL attribution are included in desktop packages', () => {
  const fontPath = path.join(
    ROOT,
    'crates/opendrive-app/assets/fonts/OpenDriveSansCJK-Regular.ttf',
  );
  const font = readFileSync(fontPath);
  assert.deepEqual([...font.subarray(0, 4)], [0, 1, 0, 0]);
  const license = read('crates/opendrive-app/assets/fonts/OFL.txt');
  assert.match(license, /SIL OPEN FONT LICENSE/i);
  assert.match(license, /Version 1\.1/);
  assert.match(license, /modified.*renamed|Reserved Font Name/i);
});

test('llm.txt and error-codes spec document all OD-* diagnostic codes', () => {
  const llm = read('llm.txt');
  const spec = read('docs/specs/reference/error-codes.md');
  const errRs = read('crates/opendrive-core/src/error_codes.rs');
  const codes = [...errRs.matchAll(/code:\s*"(OD-[A-Z]+-\d+)"/g)].map((m) => m[1]);
  assert.ok(codes.length >= 20);
  for (const code of codes) {
    assert.ok(llm.includes(code), `llm.txt missing ${code}`);
    assert.ok(spec.includes(code), `error-codes.md missing ${code}`);
  }
});
