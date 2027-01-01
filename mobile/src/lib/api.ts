const API_URL = 'https://nextcraft-api.vladdelon2-0.workers.dev';

export type SkinModel = 'steve' | 'alex';

export interface Account {
  login: string;
  skinModel: SkinModel;
}

export interface AuthResponse extends Account {
  token: string;
}

export interface ReleaseInfo {
  version: string;
  published: string;
  size: number;
}

export class ApiError extends Error {
  constructor(
    message: string,
    public readonly status: number,
  ) {
    super(message);
    this.name = 'ApiError';
  }
}

type RequestOptions = {
  method?: 'GET' | 'POST';
  body?: Record<string, string>;
  token?: string | null;
};

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
  };
  if (options.body) headers['Content-Type'] = 'application/json';
  if (options.token) headers.Authorization = `Bearer ${options.token}`;

  let response: Response;
  try {
    response = await fetch(`${API_URL}${path}`, {
      method: options.method ?? 'GET',
      headers,
      body: options.body ? JSON.stringify(options.body) : undefined,
    });
  } catch {
    throw new ApiError('Нет соединения с сервером NextCraft.', 0);
  }

  let data: unknown = null;
  const text = await response.text();
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }

  if (!response.ok) {
    const error = typeof data === 'object' && data !== null && 'error' in data ? String(data.error) : 'Ошибка сервера NextCraft.';
    throw new ApiError(error, response.status);
  }

  return data as T;
}

export function login(loginName: string, password: string) {
  return request<AuthResponse>('/api/login', {
    method: 'POST',
    body: { login: loginName, password },
  });
}

export function register(loginName: string, password: string) {
  return request<AuthResponse>('/api/register', {
    method: 'POST',
    body: { login: loginName, password },
  });
}

export function getProfile(token: string) {
  return request<Account>('/api/me', { token });
}

export function setSkinModel(token: string, model: SkinModel) {
  return request<{ skinModel: SkinModel }>('/api/skin-model', {
    method: 'POST',
    body: { model },
    token,
  });
}

export function logout(token: string) {
  return request<{ ok: true }>('/api/logout', { method: 'POST', token });
}

export function changePassword(loginName: string, password: string, newPassword: string) {
  return request<{ ok: true }>('/api/change-password', {
    method: 'POST',
    body: { login: loginName, password, newPassword },
  });
}

export function getRelease() {
  return request<ReleaseInfo>('/api/release');
}
