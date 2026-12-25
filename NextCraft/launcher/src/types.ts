export type View = 'instances' | 'new' | 'manage' | 'settings' | 'mods' | 'modpacks';

export type GameType = 'minecraft_original' | 'nextcraft_engine';
export type LoaderType = 'vanilla' | 'neoforge' | 'fabric';
export type InstanceStatus = 'not_installed' | 'in_development' | 'installed';

export interface JavaSettings {
  path: string | null;
}

export interface MemorySettings {
  memory_mb: number;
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
}

export interface GameStatus {
  instance_id: string;
  running: boolean;
  pid: number | null;
  state: string;
  exit_code: number | null;
  started_at: string | null;
  log_path: string | null;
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

export interface ModSource {
  project_id: string;
  version_id: string;
  project_slug: string | null;
  title: string | null;
  version_number: string | null;
}

export interface InstalledMod {
  file_name: string;
  enabled: boolean;
  size: number;
  title: string;
  version: string;
  loader: string;
  mod_id: string | null;
  authors: string[];
  source: ModSource | null;
  metadata_error: string | null;
}

export interface ModrinthSearchHit {
  project_id: string;
  title: string;
  description: string | null;
  slug: string;
  author: string | null;
  downloads: number;
  icon_url: string | null;
  categories: string[];
  game_versions: string[];
  loaders: string[];
}

export interface ModrinthSearchResult {
  hits: ModrinthSearchHit[];
  total_hits: number;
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
  version_id: string | null;
  project_id: string | null;
  file_name: string | null;
  dependency_type: string;
}

export interface ModrinthVersion {
  id: string;
  name: string;
  version_number: string;
  loaders: string[];
  game_versions: string[];
  files: ModrinthFile[];
  dependencies: ModrinthDependency[];
  date_published: string | null;
}

export interface ModrinthProject {
  id: string;
  slug: string;
  title: string;
  description: string | null;
  body: string | null;
  author: string | null;
  icon_url: string | null;
  downloads: number;
  categories: string[];
  source_url: string | null;
  game_versions: string[];
  loaders: string[];
}

// ---------------------------------------------------------------------------
// Modpacks
// ---------------------------------------------------------------------------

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
  required_manual: boolean;
  downloads: ModpackDownload[];
}

export interface Modpack {
  schema_version: number;
  id: string;
  name: string;
  description: string;
  minecraft_version: string;
  loader_type: LoaderType;
  loader_version: string | null;
  files: ModpackFile[];
  created_at: string;
  updated_at: string;
}

export interface ModpackSummary {
  id: string;
  name: string;
  description: string;
  minecraft_version: string;
  loader_type: LoaderType;
  loader_version: string | null;
  file_count: number;
  updated_at: string;
}
