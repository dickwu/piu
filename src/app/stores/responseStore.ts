import { create } from 'zustand';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  HttpResponse,
  ExecutionPhase,
  ExecutionProgress,
} from '@/app/types';

interface HookCapturedEvent {
  hook_id: string;
  source_request_id: string;
  execution_id: string;
  target_count: number;
}

interface VariableExpiredEvent {
  variable_id: string;
  key: string;
  match_paths: string;
}

/** Callback signatures for execution feedback toasts. */
export interface FeedbackCallbacks {
  onHookWarning: (message: string) => void;
  onHookCaptured: (event: HookCapturedEvent) => void;
  onVariableExpired: (event: VariableExpiredEvent) => void;
}

interface ResponseStore {
  requestId: string | null;
  response: HttpResponse | null;
  loading: boolean;
  error: string | null;
  phase: ExecutionPhase | null;
  executionId: string | null;
  resolvedUrl: string | null;

  cancelRequest: () => Promise<void>;
  executeRequest: (requestId: string) => Promise<void>;
  clear: () => void;
  initListener: () => Promise<UnlistenFn>;
  initFeedbackListeners: (
    callbacks: FeedbackCallbacks,
  ) => Promise<UnlistenFn>;
}

export const useResponseStore = create<ResponseStore>((set, get) => ({
  requestId: null,
  response: null,
  loading: false,
  error: null,
  phase: null,
  executionId: null,
  resolvedUrl: null,

  cancelRequest: async () => {
    const { executionId, loading } = get();
    if (loading && executionId) await invoke('cancel_request', { executionId });
  },

  executeRequest: async (requestId: string) => {
    if (get().loading) return;
    const executionId = crypto.randomUUID();
    set({
      requestId,
      loading: true,
      error: null,
      phase: 'resolving',
      executionId,
      response: null,
      resolvedUrl: null,
    });
    try {
      await invoke('execute_request_by_id', { requestId, executionId });
    } catch (err) {
      if (get().executionId !== executionId) return;
      set({
        error: err instanceof Error ? err.message : String(err),
        loading: false,
        phase: 'error',
      });
    }
  },

  clear: () =>
    set({
      loading: false,
      response: null,
      error: null,
      phase: null,
      requestId: null,
      executionId: null,
      resolvedUrl: null,
    }),

  initListener: async () => {
    return await listen<ExecutionProgress>(
      'request-progress',
      (event) => {
        const { payload } = event;
        const state = get();
        if (!state.loading || payload.execution_id !== state.executionId) return;

        switch (payload.phase) {
          case 'resolving':
            set({ phase: 'resolving' });
            break;
          case 'connecting':
            set({ phase: 'connecting', resolvedUrl: payload.url ?? null });
            break;
          case 'sending':
            set({ phase: 'sending' });
            break;
          case 'complete':
            set({
              response: payload.response ?? null,
              loading: false,
              phase: 'complete',
            });
            break;
          case 'error':
            set({
              error: payload.error ?? 'Unknown error',
              loading: false,
              phase: 'error',
            });
            break;
        }
      },
    );
  },

  initFeedbackListeners: async (callbacks: FeedbackCallbacks) => {
    const unlistenWarning = await listen<string>('hook-warning', ({ payload }) => {
      callbacks.onHookWarning(payload);
    });
    const unlistenHook = await listen<HookCapturedEvent>(
      'hook-captured',
      (event) => {
        callbacks.onHookCaptured(event.payload);
      },
    );

    const unlistenExpired = await listen<VariableExpiredEvent>(
      'variable-expired',
      (event) => {
        callbacks.onVariableExpired(event.payload);
      },
    );

    return () => {
      unlistenWarning();
      unlistenHook();
      unlistenExpired();
    };
  },
}));
