import type { Instance } from '../types';

export const DEMO_INSTANCES: Instance[] = [
  {
    id: 'demo-survival-1211',
    name: 'Demo Survival 1.21.1',
    minecraftVersion: '1.21.1',
    loaderType: 'neoforge',
    loaderVersion: '21.1.238',
    installDir: '%APPDATA%/NextCraft/instances/demo-survival-1211/minecraft',
    demo: true,
  },
  {
    id: 'demo-skyblock-fabric',
    name: 'Demo SkyBlock Fabric',
    minecraftVersion: '1.21.1',
    loaderType: 'fabric',
    loaderVersion: '0.20.1',
    installDir: '%APPDATA%/NextCraft/instances/demo-skyblock-fabric/minecraft',
    demo: true,
  },
];
