const METHOD_COLORS: Record<string, string> = {
  GET: 'var(--method-get)',
  POST: 'var(--method-post)',
  PUT: 'var(--method-put)',
  DELETE: 'var(--method-delete)',
  PATCH: 'var(--method-patch)',
  HEAD: 'var(--method-head)',
  OPTIONS: 'var(--method-options)',
};

export function methodColor(method: string): string {
  return METHOD_COLORS[method.toUpperCase()] ?? 'var(--text-secondary)';
}

export function statusColor(status: number): string {
  if (status < 100) return 'var(--error)';
  if (status < 200) return 'var(--info)';
  if (status < 300) return 'var(--success)';
  if (status < 400) return 'var(--method-patch)';
  if (status < 500) return 'var(--warning)';
  return 'var(--error)';
}

export function statusBg(status: number): string {
  return `color-mix(in srgb, ${statusColor(status)} 10%, transparent)`;
}

export const JSON_TYPE_COLORS: Record<string, string> = {
  string: 'var(--success)',
  integer: 'var(--info)',
  number: 'var(--info)',
  boolean: 'var(--method-patch)',
  null: 'var(--text-secondary)',
  object: 'var(--method-options)',
  array: 'var(--warning)',
};
