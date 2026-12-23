import { invoke } from '@tauri-apps/api/core';
import type {
  AppInfo,
  CreateInstanceInput,
  DataDirInfo,
  DeleteInstanceInput,
  DuplicateInstanceInput,
  EnsureDataDirResult,
  Instance,
  RenameInstanceInput,
  UpdateInstanceSettingsInput,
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
