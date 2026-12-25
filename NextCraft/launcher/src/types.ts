export type View = 'instances' | 'new' | 'manage' | 'settings';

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
