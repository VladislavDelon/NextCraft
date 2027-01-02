import { invoke } from '@tauri-apps/api/core';
import { toastOk } from './components/Toast';
import type {
  AppInfo,
  AuthStatus,
  CreateInstanceInput,
  CreateModpackInput,
  CreateWorldInput,
  DataDirInfo,
  DataUsage,
  DiagnosticsReport,
  GameStats,
  ResolvedInstall,
  SystemInfo,
  UserInfo,
  WorldBackup,
  WorldInfo,
  DeleteInstanceInput,
  DevicePrompt,
  DuplicateInstanceInput,
  EnsureDataDirResult,
  GameDiagnostics,
  GameStatus,
  GuestProfile,
  HealthReportSummary,
  HealthStatus,
  InstallState,
  Instance,
  InstalledMod,
  JavaInfo,
  LaunchInfo,
  LegacyDataInfo,
  LogFileInfo,
  LogReadResult,
  MigrationReport,
  Modpack,
  ModpackSummary,
  ModrinthProject,
  ModrinthSearchResult,
  ModrinthVersion,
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

export function setActiveInstance(id: string): Promise<Instance> {
  return invoke<Instance>('set_active_instance', { id });
}

export function clearActiveInstance(): Promise<void> {
  return invoke<void>('clear_active_instance');
}

export function getActiveInstance(): Promise<Instance | null> {
  return invoke<Instance | null>('get_active_instance');
}

export function detectJava(mcVersion: string): Promise<JavaInfo[]> {
  return invoke<JavaInfo[]>('detect_java', { mcVersion });
}

export function validateJavaPath(path: string, mcVersion: string): Promise<JavaInfo> {
  return invoke<JavaInfo>('validate_java_path', { path, mcVersion });
}

export function removeJava(path: string): Promise<string> {
  return invoke<string>('remove_java', { path });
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

/** Watches a fresh launch until the game reports the main menu, then toasts
 * the real spawn-to-menu time — that's the number launch tuning lives by. */
function watchMenuSeconds(instanceId: string) {
  let polls = 0;
  const tick = () => {
    gameStatus(instanceId)
      .then((status) => {
        if (!status) return;
        if (status.menu_secs != null) {
          toastOk(`Меню игры через ${status.menu_secs.toFixed(0)} с после запуска`);
          return;
        }
        if (status.running && ++polls < 150) window.setTimeout(tick, 2000);
      })
      .catch(() => {});
  };
  window.setTimeout(tick, 2000);
}

export function launchGame(instanceId: string, world?: string | null): Promise<LaunchInfo> {
  // Missing libraries would crash the game; offline launches skip the check.
  return repairMods(instanceId)
    .catch(() => [])
    .then(() => invoke<LaunchInfo>('launch_game', { instanceId, world: world ?? null }))
    .then((info) => {
      watchMenuSeconds(instanceId);
      return info;
    });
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

// ---------------------------------------------------------------------------
// Mods / Modrinth
// ---------------------------------------------------------------------------

export function modrinthSearch(
  query: string,
  minecraftVersion: string,
  loader: string,
  sort = 'relevance',
  limit = 24,
  offset = 0,
): Promise<ModrinthSearchResult> {
  return invoke<ModrinthSearchResult>('modrinth_search', {
    query,
    minecraftVersion,
    loader,
    sort,
    limit,
    offset,
  });
}

export function modrinthProject(id: string): Promise<ModrinthProject> {
  return invoke<ModrinthProject>('modrinth_project', { id });
}

export function modrinthProjectVersions(
  projectId: string,
  minecraftVersion: string,
  loader: string,
): Promise<ModrinthVersion[]> {
  return invoke<ModrinthVersion[]>('modrinth_project_versions', {
    projectId,
    minecraftVersion,
    loader,
  });
}

export function startModInstall(
  instanceId: string,
  projectId: string,
  versionId: string,
): Promise<string> {
  return invoke<string>('start_mod_install', { instanceId, projectId, versionId });
}

export function listInstanceMods(instanceId: string): Promise<InstalledMod[]> {
  return invoke<InstalledMod[]>('list_instance_mods', { instanceId });
}

export function setModEnabled(instanceId: string, fileName: string, enabled: boolean): Promise<void> {
  return invoke<void>('set_mod_enabled', { instanceId, fileName, enabled });
}

export function deleteMod(instanceId: string, fileName: string, confirmName: string): Promise<void> {
  return invoke<void>('delete_mod', { instanceId, fileName, confirmName });
}

export function openModsFolder(instanceId: string): Promise<string> {
  return invoke<string>('open_mods_folder', { instanceId });
}

// ---------------------------------------------------------------------------
// Modpacks
// ---------------------------------------------------------------------------

export function listModpacks(): Promise<ModpackSummary[]> {
  return invoke<ModpackSummary[]>('list_modpacks');
}

export function getModpack(id: string): Promise<Modpack> {
  return invoke<Modpack>('get_modpack', { id });
}

export function createModpack(input: CreateModpackInput): Promise<Modpack> {
  return invoke<Modpack>('create_modpack', { input });
}

export function renameModpack(id: string, name: string): Promise<Modpack> {
  return invoke<Modpack>('rename_modpack', { input: { id, name } });
}

export function deleteModpack(id: string): Promise<void> {
  return invoke<void>('delete_modpack', { id });
}

export function addModpackMod(modpackId: string, versionId: string): Promise<Modpack> {
  return invoke<Modpack>('add_modpack_mod', { input: { modpackId, versionId } });
}

export function removeModpackFile(modpackId: string, path: string): Promise<Modpack> {
  return invoke<Modpack>('remove_modpack_file', { input: { modpackId, path } });
}

export function importModpack(path: string): Promise<Modpack> {
  return invoke<Modpack>('import_modpack', { path });
}

export function exportModpack(id: string, dest?: string): Promise<string> {
  return invoke<string>('export_modpack', { id, dest: dest ?? null });
}

export function installModpack(instanceId: string, modpackId: string): Promise<string> {
  return invoke<string>('install_modpack', { instanceId, modpackId });
}

export function createInstanceFromModpack(modpackId: string, name: string): Promise<Instance> {
  return invoke<Instance>('create_instance_from_modpack', {
    input: { modpackId, name },
  });
}

export function modpackCatalogSearch(
  query: string,
  minecraftVersion: string | null,
  loader: string | null,
  sort = 'relevance',
  limit = 24,
  offset = 0,
): Promise<ModrinthSearchResult> {
  return invoke<ModrinthSearchResult>('modpack_catalog_search', {
    query,
    minecraftVersion,
    loader,
    sort,
    limit,
    offset,
  });
}

export function downloadModrinthModpack(
  projectId: string,
  minecraftVersion: string | null,
  loader: string | null,
): Promise<Modpack> {
  return invoke<Modpack>('download_modrinth_modpack', {
    projectId,
    minecraftVersion,
    loader,
  });
}

// ---------------------------------------------------------------------------
// Guest profile
// ---------------------------------------------------------------------------

export function guestProfile(): Promise<GuestProfile> {
  return invoke<GuestProfile>('guest_profile');
}

export function setGuestName(name: string): Promise<GuestProfile> {
  return invoke<GuestProfile>('set_guest_name', { name });
}

// ---------------------------------------------------------------------------
// Stage L15 — worlds, backups, statistics
// ---------------------------------------------------------------------------

export function listWorlds(instanceId?: string | null): Promise<WorldInfo[]> {
  return invoke<WorldInfo[]>('list_worlds', { instanceId: instanceId ?? null });
}

export function worldCover(instanceId: string, world: string): Promise<string | null> {
  return invoke<string | null>('world_cover', { instanceId, world });
}

export function renameWorld(instanceId: string, world: string, name: string): Promise<string> {
  return invoke<string>('rename_world', { instanceId, world, name });
}

export function worldBackups(instanceId: string, world: string): Promise<WorldBackup[]> {
  return invoke<WorldBackup[]>('world_backups', { instanceId, world });
}

export function backupWorld(instanceId: string, world: string): Promise<WorldBackup> {
  return invoke<WorldBackup>('backup_world', { instanceId, world });
}

export function restoreWorldBackup(
  instanceId: string,
  world: string,
  fileName: string,
): Promise<string> {
  return invoke<string>('restore_world_backup', { instanceId, world, fileName });
}

export function deleteWorldBackup(
  instanceId: string,
  world: string,
  fileName: string,
): Promise<void> {
  return invoke<void>('delete_world_backup', { instanceId, world, fileName });
}

export function deleteWorld(instanceId: string, world: string): Promise<WorldBackup> {
  return invoke<WorldBackup>('delete_world', { instanceId, world });
}

export function createWorld(input: CreateWorldInput): Promise<WorldInfo> {
  return invoke<WorldInfo>('create_world', { input });
}

export function openWorldFolder(instanceId: string, world: string): Promise<string> {
  return invoke<string>('open_world_folder', { instanceId, world });
}

export function gameStats(): Promise<GameStats> {
  return invoke<GameStats>('game_stats');
}

export function dataUsage(): Promise<DataUsage> {
  return invoke<DataUsage>('data_usage');
}

// ---------------------------------------------------------------------------
// Stage L16 — local users, system info, mod catalog, diagnostics
// ---------------------------------------------------------------------------

export function needsUserSetup(): Promise<boolean> {
  return invoke<boolean>('needs_user_setup');
}

export function currentLocalUser(): Promise<UserInfo | null> {
  return invoke<UserInfo | null>('current_local_user');
}

export function listLocalUsers(): Promise<UserInfo[]> {
  return invoke<UserInfo[]>('list_local_users');
}

export function createLocalUser(username: string, password: string): Promise<UserInfo> {
  return invoke<UserInfo>('create_local_user', { username, password });
}

export function loginLocalUser(username: string, password: string): Promise<UserInfo> {
  return invoke<UserInfo>('login_local_user', { username, password });
}

export function loginAsGuest(): Promise<UserInfo> {
  return invoke<UserInfo>('login_as_guest');
}

export function logoutLocalUser(): Promise<void> {
  return invoke<void>('logout_local_user');
}

export function switchLocalUser(userId: string): Promise<UserInfo> {
  return invoke<UserInfo>('switch_local_user', { userId });
}

export function changeLocalPassword(
  userId: string,
  currentPassword: string,
  newPassword: string,
): Promise<void> {
  return invoke<void>('change_local_password', { userId, currentPassword, newPassword });
}

export function deleteLocalUser(userId: string, confirmUsername: string): Promise<void> {
  return invoke<void>('delete_local_user', { userId, confirmUsername });
}

export function setSkinModel(userId: string, model: 'steve' | 'alex'): Promise<UserInfo> {
  return invoke<UserInfo>('set_skin_model', { userId, model });
}

/** Pushes pending account data (skin, playtime) and pulls server-side changes.
 *  Resolves `true` when the server copy replaced the local skin file. */
export function syncAccount(): Promise<boolean> {
  return invoke<boolean>('sync_account');
}

/** PNG bytes of the active user's skin file, when present. */
export function playerSkin(): Promise<number[] | null> {
  return invoke<number[] | null>('player_skin');
}

// ------------------------------------------------------------------ friends

export interface FriendEntry {
  login: string;
  since: number;
}

export interface FriendList {
  friends: FriendEntry[];
  incoming: FriendEntry[];
  outgoing: FriendEntry[];
}

export interface GameInvite {
  id: number;
  fromLogin: string;
  text: string;
  sentAt: number;
}

export function friendsList(): Promise<FriendList> {
  return invoke<FriendList>('friends_list');
}

export function friendRequest(login: string): Promise<void> {
  return invoke<void>('friend_request', { login });
}

export function friendAccept(login: string): Promise<void> {
  return invoke<void>('friend_accept', { login });
}

export function friendDecline(login: string): Promise<void> {
  return invoke<void>('friend_decline', { login });
}

export function friendRemove(login: string): Promise<void> {
  return invoke<void>('friend_remove', { login });
}

export function friendInvite(login: string, text: string): Promise<void> {
  return invoke<void>('friend_invite', { login, text });
}

export function invitesList(): Promise<{ invites: GameInvite[] }> {
  return invoke<{ invites: GameInvite[] }>('invites_list');
}

// ------------------------------------------------------------------ cape

export function setCape(png: number[]): Promise<void> {
  return invoke<void>('set_cape', { png });
}

export function clearCape(): Promise<void> {
  return invoke<void>('clear_cape');
}

/** PNG bytes of the active user's cape, when present. */
export function playerCape(): Promise<number[] | null> {
  return invoke<number[] | null>('player_cape');
}

export function deleteAccountEverywhere(userId: string, password: string): Promise<void> {
  return invoke<void>('delete_account_everywhere', { userId, password });
}

export function systemInfo(): Promise<SystemInfo> {
  return invoke<SystemInfo>('system_info');
}

export function recommendedMemoryMb(): Promise<number> {
  return invoke<number>('recommended_memory_mb');
}

export function modCatalogSearch(params: {
  query: string;
  minecraftVersion?: string | null;
  loader?: string | null;
  category?: string | null;
  sort?: string | null;
  limit?: number | null;
  offset?: number | null;
}): Promise<ModrinthSearchResult> {
  return invoke<ModrinthSearchResult>('mod_catalog_search', {
    query: params.query,
    minecraftVersion: params.minecraftVersion ?? null,
    loader: params.loader ?? null,
    category: params.category ?? null,
    sort: params.sort ?? null,
    limit: params.limit ?? null,
    offset: params.offset ?? null,
  });
}

export function modrinthProjectVersionsAll(projectId: string): Promise<ModrinthVersion[]> {
  return invoke<ModrinthVersion[]>('modrinth_project_versions_all', { projectId });
}

export function modInstallPreview(
  instanceId: string,
  projectId: string,
  versionId: string,
): Promise<ResolvedInstall> {
  return invoke<ResolvedInstall>('mod_install_preview', { instanceId, projectId, versionId });
}

export function startBulkModInstall(
  instanceId: string,
  mods: { projectId: string; versionId: string }[],
): Promise<string> {
  return invoke<string>('start_bulk_mod_install', {
    instanceId,
    mods: mods.map((m) => [m.projectId, m.versionId]),
  });
}

export function runSystemDiagnostics(): Promise<DiagnosticsReport> {
  return invoke<DiagnosticsReport>('run_system_diagnostics');
}

export function checkWorld(instanceId: string, world: string): Promise<DiagnosticsReport> {
  return invoke<DiagnosticsReport>('check_world', { instanceId, world });
}

export function saveDiagnosticsReport(report: DiagnosticsReport): Promise<string> {
  return invoke<string>('save_diagnostics_report', { report });
}

export function getUserSettings(): Promise<Record<string, unknown>> {
  return invoke<Record<string, unknown>>('get_user_settings');
}

export function setUserSettings(settings: Record<string, unknown>): Promise<Record<string, unknown>> {
  return invoke<Record<string, unknown>>('set_user_settings', { settings });
}

// Активная версия Minecraft и инстанс для установки модов
export function setActiveMinecraftVersion(version: string): Promise<void> {
  return invoke<void>('set_active_minecraft_version', { version });
}

export function getActiveMinecraftVersion(): Promise<string | null> {
  return invoke<string | null>('get_active_minecraft_version');
}

// ---------------------------------------------------------------------------
// Stage L19 — System Health Center + launcher logs
// ---------------------------------------------------------------------------

export function startHealthCheck(): Promise<void> {
  return invoke<void>('start_health_check');
}

export function healthStatus(): Promise<HealthStatus> {
  return invoke<HealthStatus>('health_status');
}

export function cancelHealthCheck(): Promise<boolean> {
  return invoke<boolean>('cancel_health_check');
}

export function listHealthReports(): Promise<HealthReportSummary[]> {
  return invoke<HealthReportSummary[]>('list_health_reports');
}

export function getHealthReport(file: string): Promise<Record<string, unknown>> {
  return invoke<Record<string, unknown>>('get_health_report', { file });
}

export function listLogFiles(): Promise<LogFileInfo[]> {
  return invoke<LogFileInfo[]>('list_log_files');
}

export function readLauncherLog(
  file: string,
  level?: string,
  component?: string,
  query?: string,
  maxLines?: number,
): Promise<LogReadResult> {
  return invoke<LogReadResult>('read_launcher_log', {
    file,
    level: level ?? null,
    component: component ?? null,
    query: query ?? null,
    maxLines: maxLines ?? null,
  });
}

export function exportLauncherLogs(): Promise<string> {
  return invoke<string>('export_launcher_logs');
}

export function frontendLogEvent(
  level: string,
  component: string | undefined,
  message: string,
): Promise<void> {
  return invoke<void>('frontend_log_event', {
    level,
    component: component ?? null,
    message,
  });
}

export function openLogsFolder(): Promise<void> {
  return invoke<void>('open_logs_folder');
}

export function renameLocalUser(userId: string, password: string, newUsername: string): Promise<UserInfo> {
  return invoke<UserInfo>('rename_local_user', { userId, password, newUsername });
}

export function listResourcePacks(kind: PackKind, instanceId: string): Promise<string[]> {
  return invoke<string[]>('list_resource_packs', { kind, instanceId });
}

export function addResourcePack(kind: PackKind, instanceId: string, source: string): Promise<void> {
  return invoke<void>('add_resource_pack', { kind, instanceId, source });
}

export function deleteResourcePack(kind: PackKind, instanceId: string, fileName: string): Promise<void> {
  return invoke<void>('delete_resource_pack', { kind, instanceId, fileName });
}

export function openResourcePacksFolder(kind: PackKind, instanceId: string): Promise<void> {
  return invoke<void>('open_resource_packs_folder', { kind, instanceId });
}

export function repairMods(instanceId: string): Promise<string[]> {
  return invoke<string[]>('repair_mods', { instanceId });
}

export function searchResourcePacks(kind: PackKind, query: string, minecraftVersion: string | null): Promise<ModrinthSearchResult> {
  return invoke<ModrinthSearchResult>('search_resource_packs', { kind, query, minecraftVersion });
}

export function installResourcePack(kind: PackKind, instanceId: string, projectId: string): Promise<string> {
  return invoke<string>('install_resource_pack', { kind, instanceId, projectId });
}

export function setPlayerSkin(png: number[]): Promise<void> {
  return invoke<void>('set_player_skin', { png });
}

export function checkModConflicts(instanceId: string, projectId: string, versionId: string): Promise<string[]> {
  return invoke<string[]>('check_mod_conflicts', { instanceId, projectId, versionId });
}

export function installedModCategories(instanceId: string): Promise<Record<string, string[]>> {
  return invoke<Record<string, string[]>>('installed_mod_categories', { instanceId });
}

export type PackKind = 'resourcepacks' | 'shaderpacks';

export interface InstalledState {
  versionId: string | null;
  enabled: boolean;
}

export function installedMod(instanceId: string, projectId: string, slug: string): Promise<InstalledState | null> {
  return invoke<InstalledState | null>('installed_mod', { instanceId, projectId, slug });
}

export interface ImportReport {
  name: string;
  files: number;
}

export function importIntoInstance(instanceId: string, path: string, kind: 'world' | 'pack'): Promise<ImportReport> {
  return invoke<ImportReport>('import_into_instance', { instanceId, path, kind });
}

export function openUrl(url: string): Promise<void> {
  return invoke<void>('open_url', { url });
}

/** Custom click sound file, or null when the launcher has none. */
export function clickSound(): Promise<string | null> {
  return invoke<string | null>('click_sound');
}

export function readGameLog(instanceId: string): Promise<string> {
  return invoke<string>('read_game_log', { instanceId });
}

export function readCrashReport(instanceId: string, name: string): Promise<string> {
  return invoke<string>('read_crash_report', { instanceId, name });
}

export interface MusicTrack {
  file: string;
  name: string;
}

export function musicList(): Promise<MusicTrack[]> {
  return invoke<MusicTrack[]>('music_list');
}

export function musicRead(file: string): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>('music_read', { file });
}

export function openMusicFolder(): Promise<void> {
  return invoke<void>('open_music_folder');
}

export function setPhonk(enabled: boolean): Promise<void> {
  return invoke<void>('set_phonk', { enabled });
}

export function capeUnlocked(): Promise<boolean> {
  return invoke<boolean>('cape_unlocked');
}

export function unlockCape(): Promise<void> {
  return invoke<void>('unlock_cape');
}

export function getPhonk(): Promise<boolean> {
  return invoke<boolean>('get_phonk');
}
