export type View =
  | 'home'
  | 'servers'
  | 'shaders'
  | 'mods'
  | 'worlds'
  | 'settings'
  | 'engine'
  | 'account'
  | 'resourcepacks'
  | 'new'
  | 'manage';

export type GameType = 'minecraft_original' | 'nextcraft_engine';
export type LoaderType = 'vanilla' | 'neoforge' | 'fabric';
export type InstanceStatus = 'not_installed' | 'in_development' | 'installed';

export interface JavaSettings {
  path: string | null;
}

export interface MemorySettings {
  memory_mb: number;
  /** "auto" — launcher picks a safe value; "manual" — use memory_mb. */
  mode?: 'auto' | 'manual' | string;
}

export interface EngineSettings {
  runtime_version: string | null;
  runtime_path: string | null;
  user_data_dir: string;
}

export interface Instance {
  schema_version: number;
  id: string;
  name: string;
  game_type: GameType;
  minecraft_version: string | null;
  loader_type: LoaderType | null;
  loader_version: string | null;
  status: InstanceStatus;
  game_directory: string;
  java_settings: JavaSettings | null;
  memory_settings: MemorySettings;
  engine_settings: EngineSettings | null;
  created_at: string;
  updated_at: string;
  /** Active instance used for automatic mod installation and version filtering */
  active?: boolean;
}

export interface CreateInstanceInput {
  name: string;
  game_type: GameType;
  minecraft_version: string | null;
  loader_type: LoaderType | null;
  loader_version: string | null;
}

export interface RenameInstanceInput {
  id: string;
  name: string;
}

export interface DuplicateInstanceInput {
  id: string;
  new_name: string | null;
}

export interface DeleteInstanceInput {
  id: string;
  confirm_name: string;
}

export interface UpdateSettingsPatch {
  java_settings?: JavaSettings | null;
  memory_settings?: MemorySettings | null;
  engine_settings?: EngineSettings | null;
}

export interface UpdateInstanceSettingsInput {
  id: string;
  patch: UpdateSettingsPatch;
}

export interface AppInfo {
  name: string;
  version: string;
  os: string;
  osVersion: string;
  appVersion: string;
}

export interface DataDirInfo {
  path: string;
  exists: boolean;
}

export interface EnsureDataDirResult {
  path: string;
  rootExisted: boolean;
  createdDirs: string[];
}

export interface LegacyDataInfo {
  path: string;
  exists: boolean;
  migrated: boolean;
  files: number;
  bytes: number;
}

export interface MigrationReport {
  migratedFiles: number;
  skippedExisting: number;
  conflicts: number;
  backupPath: string;
}

export interface JavaInfo {
  path: string;
  version: string;
  spec_version: number;
  compatible: boolean;
  managed: boolean;
  source: string;
}

export type JobStatus = 'running' | 'done' | 'error' | 'cancelled';

export interface InstallState {
  job_id: string;
  instance_id: string;
  version: string;
  stage: string;
  current: string;
  done: number;
  total: number;
  bytes_done: number;
  bytes_total: number;
  percent: number;
  status: JobStatus;
  error: string | null;
  result: string | null;
  started_at: string;
  finished_at: string | null;
}

export interface VerifyReport {
  version: string;
  checked: number;
  missing: number;
  corrupt: number;
  ok: boolean;
}

export interface DevicePrompt {
  user_code: string;
  verification_uri: string;
  verification_uri_complete: string | null;
  expires_in: number;
  interval: number;
}

export interface MinecraftProfile {
  name: string;
  uuid: string;
}

export type AuthPhase = 'signed_out' | 'awaiting' | 'signed_in' | 'error';

export interface AuthStatus {
  phase: AuthPhase;
  prompt: DevicePrompt | null;
  profile: MinecraftProfile | null;
  error: string | null;
  has_stored_session: boolean;
}

export interface LaunchInfo {
  instance_id: string;
  pid: number;
  log_path: string;
  /** true — offline-режим (userType=legacy), без Microsoft-аккаунта. */
  offline: boolean;
}

export interface GameStatus {
  instance_id: string;
  running: boolean;
  pid: number | null;
  state: string;
  exit_code: number | null;
  started_at: string | null;
  log_path: string | null;
  /** Seconds from spawn to the main menu, once the game log reports it. */
  menu_secs: number | null;
}

export interface GameDiagnostics {
  instance_id: string;
  running: boolean;
  pid: number | null;
  state: string;
  exit_code: number | null;
  started_at: string | null;
  log_path: string | null;
  log_tail: string[];
  game_dir: string | null;
  latest_crash_report: string | null;
  crash_reports: string[];
}

// ---------------------------------------------------------------------------
// Mods / Modrinth
// ---------------------------------------------------------------------------

// NOTE: mod/modpack/modrinth structs in Rust serialize with
// `rename_all = "camelCase"`, so the wire format uses camelCase keys.
export interface ModSource {
  projectId: string;
  versionId: string;
  projectSlug: string | null;
  title: string | null;
  versionNumber: string | null;
}

export interface InstalledMod {
  fileName: string;
  enabled: boolean;
  size: number;
  title: string;
  version: string;
  loader: string;
  modId: string | null;
  authors: string[];
  depends?: string[];
  source: ModSource | null;
  metadataError: string | null;
}

export interface ModrinthSearchHit {
  projectId: string;
  title: string;
  description: string | null;
  slug: string;
  author: string | null;
  downloads: number;
  iconUrl: string | null;
  categories: string[];
  gameVersions: string[];
  loaders: string[];
}

export interface ModrinthSearchResult {
  hits: ModrinthSearchHit[];
  totalHits: number;
  offset: number;
  limit: number;
}

export interface ModrinthFile {
  url: string;
  filename: string;
  hashes: { sha1?: string; sha512?: string; sha256?: string } | null;
  size: number | null;
}

export interface ModrinthDependency {
  versionId: string | null;
  projectId: string | null;
  fileName: string | null;
  dependencyType: string;
}

export interface ModrinthVersion {
  id: string;
  name: string;
  versionNumber: string;
  loaders: string[];
  gameVersions: string[];
  files: ModrinthFile[];
  dependencies: ModrinthDependency[];
  datePublished: string | null;
  changelog?: string | null;
}

export interface ModrinthProject {
  id: string;
  slug: string;
  title: string;
  description: string | null;
  body: string | null;
  author: string | null;
  iconUrl: string | null;
  downloads: number;
  categories: string[];
  sourceUrl: string | null;
  gallery?: string[];
  followers?: number;
  gameVersions: string[];
  loaders: string[];
}

// ---------------------------------------------------------------------------
// Modpacks
// ---------------------------------------------------------------------------

export type ModpackCategory =
  | 'vanilla'
  | 'fantasy'
  | 'industrial'
  | 'hardcore'
  | 'adventure'
  | 'technology'
  | 'magic'
  | 'exploration'
  | 'other';

export interface ModpackDownload {
  url: string;
  hashes: { sha1?: string; sha512?: string; sha256?: string } | null;
  size: number | null;
}

export interface ModpackFile {
  path: string;
  hashes: { sha1?: string; sha512?: string; sha256?: string } | null;
  size: number | null;
  env: string | null;
  requiredManual: boolean;
  downloads: ModpackDownload[];
}

export interface Modpack {
  schemaVersion: number;
  id: string;
  name: string;
  description: string;
  minecraftVersion: string;
  loaderType: LoaderType;
  loaderVersion: string | null;
  files: ModpackFile[];
  createdAt: string;
  updatedAt: string;
  category?: ModpackCategory;
}

export interface ModpackSummary {
  id: string;
  name: string;
  description: string;
  minecraftVersion: string;
  loaderType: LoaderType;
  loaderVersion: string | null;
  fileCount: number;
  updatedAt: string;
  category?: ModpackCategory;
}

export interface CreateModpackInput {
  name: string;
  description?: string;
  minecraftVersion: string;
  loaderType: LoaderType;
  loaderVersion?: string | null;
  category?: ModpackCategory;
}

// ---------------------------------------------------------------------------
// Guest profile + NextCraft Engine (Stage L9)
// ---------------------------------------------------------------------------

export interface GuestProfile {
  name: string;
  createdAt: string;
}

export interface EngineWorld {
  name: string;
  seed: number;
  createdAt: string;
  renderDistance: number | null;
  backend: string | null;
  savedChunks: number;
  hasPlayerState: boolean;
  sizeBytes?: number;
}

export interface EngineStatus {
  exeFound: boolean;
  exePath: string | null;
  searchedPaths: string[];
  dataDir: string;
  worldsDir: string;
}

export interface EngineLaunchInfo {
  world: string;
  pid: number;
  exePath: string;
  logPath: string;
}

export interface EngineGameStatus {
  world: string;
  running: boolean;
  pid: number | null;
  state: string;
  exitCode: number | null;
  startedAt: string | null;
  logPath: string | null;
}

export interface CreateEngineWorldInput {
  name: string;
  seed?: string | null;
  renderDistance?: number | null;
  backend?: string | null;
}

// ---------------------------------------------------------------------------
// Stage L15 — worlds, backups, statistics
// ---------------------------------------------------------------------------

export interface WorldSize {
  total_bytes: number;
  region_bytes: number;
  playerdata_bytes: number;
  data_bytes: number;
  nether_bytes: number;
  end_bytes: number;
  other_bytes: number;
}

export interface WorldInfo {
  instance_id: string;
  profile_name: string;
  game_type: GameType;
  minecraft_version: string | null;
  loader_type: string | null;
  world: string;
  display_name: string;
  path: string;
  size: WorldSize;
  file_count: number;
  region_count: number;
  dimension_count: number;
  created_at: string | null;
  last_saved_at: string | null;
  play_time_seconds: number | null;
  has_icon: boolean;
}

export interface CreateWorldInput {
  instanceId: string;
  name: string;
  seed?: string | null;
  gameMode: string; // "survival", "creative", "adventure", "spectator"
  difficulty: string; // "peaceful", "easy", "normal", "hard"
  enableCheats: boolean;
  generateStructures: boolean;
}

export interface WorldBackup {
  instance_id: string;
  world: string;
  file_name: string;
  path: string;
  size_bytes: number;
  created_at: string;
}

export interface GameSession {
  id: string;
  kind: string;
  ref_id: string;
  pid: number;
  started_at: string;
  ended_at: string | null;
  exit_code: number | null;
}

export interface RefStats {
  ref_id: string;
  sessions: number;
  play_seconds: number;
  last_started_at: string | null;
}

export interface DayBucket {
  date: string;
  seconds: number;
}

export interface GameStats {
  total_sessions: number;
  total_play_seconds: number;
  running_sessions: number;
  interrupted_sessions: number;
  last_session_at: string | null;
  by_ref: RefStats[];
  by_day: DayBucket[];
  sessions: GameSession[];
}

export interface DataUsageEntry {
  name: string;
  bytes: number;
}

export interface DataUsage {
  total_bytes: number;
  entries: DataUsageEntry[];
}

// ---------------------------------------------------------------------------
// Stage L16 — local users, system info, diagnostics
// ---------------------------------------------------------------------------

export interface UserInfo {
  id: string;
  username: string;
  isGuest: boolean;
  createdAt: string;
  /** Registered on the NextCraft account service (not only on this PC). */
  online: boolean;
  /** `steve`: 4 px arms, `alex`: 3 px arms. */
  skinModel: 'steve' | 'alex';
}

export interface SystemInfo {
  os: string;
  osVersion: string;
  arch: string;
  totalRamBytes: number;
  availableRamBytes: number;
  cpuCores: number;
  logicalCpus: number;
}

export interface CheckItem {
  name: string;
  /** "ok" | "warn" | "error" | "info" | "skip" */
  status: string;
  detail: string;
  /** Health-center grouping ("launcher", "storage", "java", ...). */
  component?: string;
  /** Stable machine-readable error code, when applicable. */
  code?: string;
  recommendation?: string;
}

export interface DiagnosticsReport {
  checkedAt: string;
  ok: number;
  warnings: number;
  errors: number;
  items: CheckItem[];
}

// ---------------------------------------------------------------------------
// Stage L19 — System Health Center + launcher logs
// ---------------------------------------------------------------------------

export interface HealthStatus {
  /** "idle" | "running" | "done" | "cancelled" | "error" */
  state: string;
  percent: number;
  currentComponent: string;
  items: CheckItem[];
  ok: number;
  warnings: number;
  errors: number;
  skipped: number;
  startedAt: string | null;
  finishedAt: string | null;
  reportPath: string | null;
  error: string | null;
}

export interface HealthReportSummary {
  file: string;
  checkedAt: string;
  ok: number;
  warnings: number;
  errors: number;
  total: number;
}

export interface LogFileInfo {
  name: string;
  size: number;
  modified: number | null;
}

export interface LogEntry {
  ts: string;
  level: string;
  component: string;
  message: string;
}

export interface LogReadResult {
  file: string;
  totalLines: number;
  returned: number;
  truncated: boolean;
  entries: LogEntry[];
}

export interface ResolvedModFile {
  version: ModrinthVersion;
  file: ModrinthFile;
  projectId: string;
  requiredBy: string[];
}

export interface DependencyWarning {
  projectId: string;
  message: string;
}

export interface ResolvedInstall {
  files: ResolvedModFile[];
  warnings: DependencyWarning[];
}
