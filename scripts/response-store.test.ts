import { expect, mock, test } from 'bun:test';

test('cancel targets the active execution and late errors cannot replace a newer response', async () => {
  let rejectFirst!: (error: Error) => void;
  let progress!: (event: { payload: Record<string, unknown> }) => void;
  const invoke = mock((command: string, args: { requestId?: string }) => {
    if (command === 'execute_request_by_id' && args.requestId === 'first') {
      return new Promise<void>((_, reject) => { rejectFirst = reject; });
    }
    return Promise.resolve();
  });
  mock.module('@tauri-apps/api/core', () => ({ invoke }));
  mock.module('@tauri-apps/api/event', () => ({
    listen: async (_: string, handler: typeof progress) => {
      progress = handler;
      return () => {};
    },
  }));
  const { useResponseStore } = await import('../src/app/stores/responseStore');
  const store = useResponseStore.getState;
  const dispose = await store().initListener();
  const first = store().executeRequest('first');
  const firstId = store().executionId;
  await store().executeRequest('duplicate');
  expect(invoke).toHaveBeenCalledTimes(1);
  await store().cancelRequest();
  expect(invoke).toHaveBeenLastCalledWith('cancel_request', { executionId: firstId });
  store().clear();
  expect(store().loading).toBe(false);
  await store().executeRequest('second');
  const secondId = store().executionId;
  progress({ payload: { phase: 'error', execution_id: firstId, error: 'stale' } });
  expect(store().loading).toBe(true);
  progress({ payload: { phase: 'complete', execution_id: secondId, response: { status: 200 } } });
  rejectFirst(new Error('cancelled'));
  await first;
  expect(store().response?.status).toBe(200);
  expect(store().error).toBeNull();
  dispose();
  store().clear();
  mock.restore();
});
