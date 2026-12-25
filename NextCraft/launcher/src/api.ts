import { invoke } from '@tauri-apps/api/core';
import type {
  AppInfo,
  AuthStatus,
  CreateInstanceInput,
  DataDirInfo,
  DeleteInstanceInput,
  DevicePrompt,
  DuplicateInstanceInput,
  EnsureDataDirResult,
  GameDiagnostics,
  GameStatus,
  InstallState,
  Instance,
  JavaInfo,
  LaunchInfo,
  LegacyDataInfo,
  MigrationReport,
  RenameInstanceInput,
  UpdateInstanceSettingsInput,
  VerifyReport,
} from './types';

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('get_app_info');
}

export function getDataDir(): Promise<DataDirInfo> {
  return invoke<DataDirInfo>('get_data_dir');
}

export function ensureDataDir(): Promise<EnsureDataDirResult> {
  return invoke<EnsureDataDirResult>('ensure_data_dir');
}

export function listInstances(): Promise<Instance[]> {
  return invoke<Instance[]>('list_instances');
}

export function getInstance(id: string): Promise<Instance> {
  return invoke<Instance>('get_instance', { id });
}

export function createInstance(input: CreateInstanceInput): Promise<Instance> {
  return invoke<Instance>('create_instance', { input });
}

export function renameInstance(input: RenameInstanceInput): Promise<Instance> {
  return invoke<Instance>('rename_instance', { input });
}

export function duplicateInstance(input: DuplicateInstanceInput): Promise<Instance> {
  return invoke<Instance>('duplicate_instance', { input });
}

export function deleteInstance(input: DeleteInstanceInput): Promise<void> {
  return invoke<void>('delete_instance', { input });
}

export function updateInstanceSettings(input: UpdateInstanceSettingsInput): Promise<Instance> {
  return invoke<Instance>('update_instance_settings', { input });
}

export function detectJava(mcVersion: string): Promise<JavaInfo[]> {
  return invoke<JavaInfo[]>('detect_java', { mcVersion });
}

export function validateJavaPath(path: string, mcVersion: string): Promise<JavaInfo> {
  return invoke<JavaInfo>('validate_java_path', { path, mcVersion });
}

export function minecraftVersions(): Promise<string[]> {
  return invoke<string[]>('minecraft_versions');
}

export function minecraftVersionInfo(version: string): Promise<{ id: string; java_major: number; asset_index: string }> {
  return invoke('minecraft_version_info', { version });
}

export function startMinecraftInstall(instanceId: string): Promise<string> {
  return invoke<string>('start_minecraft_install', { instanceId });
}

export function neoforgeVersions(): Promise<string[]> {
  return invoke<string[]>('neoforge_versions');
}

export function startNeoforgeInstall(instanceId: string): Promise<string> {
  return invoke<string>('start_neoforge_install', { instanceId });
}

export function fabricLoaderVersions(): Promise<string[]> {
  return invoke<string[]>('fabric_loader_versions');
}

export function startFabricInstall(instanceId: string): Promise<string> {
  return invoke<string>('start_fabric_install', { instanceId });
}

export function legacyDataInfo(): Promise<LegacyDataInfo> {
  return invoke<LegacyDataInfo>('legacy_data_info');
}

export function migrateLegacyData(): Promise<MigrationReport> {
  return invoke<MigrationReport>('migrate_legacy_data');
}

export function installStatus(jobId: string): Promise<InstallState | null> {
  return invoke<InstallState | null>('install_status', { jobId });
}

export function installStatusForInstance(instanceId: string): Promise<InstallState | null> {
  return invoke<InstallState | null>('install_status_for_instance', { instanceId });
}

export function cancelInstall(jobId: string): Promise<boolean> {
  return invoke<boolean>('cancel_install', { jobId });
}

export function verifyInstance(instanceId: string): Promise<VerifyReport> {
  return invoke<VerifyReport>('verify_instance', { instanceId });
}

export function startJavaInstall(): Promise<string> {
  return invoke<string>('start_java_install');
}

export function authStatus(): Promise<AuthStatus> {
  return invoke<AuthStatus>('auth_status');
}

export function beginMicrosoftLogin(): Promise<DevicePrompt> {
  return invoke<DevicePrompt>('begin_microsoft_login');
}

export function cancelMicrosoftLogin(): Promise<boolean> {
  return invoke<boolean>('cancel_microsoft_login');
}

export function microsoftLogout(): Promise<void> {
  return invoke<void>('microsoft_logout');
}

export function openLoginPage(): Promise<void> {
  return invoke<void>('open_login_page');
}

export function launchGame(instanceId: string): Promise<LaunchInfo> {
  return invoke<LaunchInfo>('launch_game', { instanceId });
}

export function gameStatus(instanceId: string): Promise<GameStatus | null> {
  return invoke<GameStatus | null>('game_status', { instanceId });
}

export function stopGame(instanceId: string): Promise<boolean> {
  return invoke<boolean>('stop_game', { instanceId });
}

export function openGameLog(instanceId: string): Promise<string> {
  return invoke<string>('open_game_log', { instanceId });
}

export function gameDiagnostics(instanceId: string): Promise<GameDiagnostics> {
  return invoke<GameDiagnostics>('game_diagnostics', { instanceId });
}

export function openInstanceFolder(instanceId: string): Promise<string> {
  return invoke<string>('open_instance_folder', { instanceId });
}

export function openCrashReport(instanceId: string): Promise<string> {
  return invoke<string>('open_crash_report', { instanceId });
}
