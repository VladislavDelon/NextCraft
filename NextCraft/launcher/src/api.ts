import { invoke } from '@tauri-apps/api/core';
import type { AppInfo, DataDirInfo, EnsureDataDirResult } from './types';

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('get_app_info');
}

export function getDataDir(): Promise<DataDirInfo> {
  return invoke<DataDirInfo>('get_data_dir');
}

export function ensureDataDir(): Promise<EnsureDataDirResult> {
  return invoke<EnsureDataDirResult>('ensure_data_dir');
}
