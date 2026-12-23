export type View = 'instances' | 'new' | 'manage' | 'settings';

export type LoaderType = 'vanilla' | 'neoforge' | 'fabric';

export interface Instance {
  id: string;
  name: string;
  minecraftVersion: string;
  loaderType: LoaderType;
  loaderVersion: string;
  installDir: string;
  engine?: 'standard' | 'nextcraft';
  demo?: boolean;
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
