import { create } from 'zustand';
import type { RequestConfig } from '@/app/types';
import { defaultRequestConfig } from '@/app/types';

interface RequestEditorStore {
  activeRequestId: string | null;
  version: number | null;
  config: RequestConfig;
  activeTab: 'params' | 'headers' | 'body' | 'auth' | 'info';
  isDirty: boolean;
  requestModalOpen: boolean;

  setActiveRequest: (id: string | null, config: RequestConfig, version: number | null) => void;
  updateConfig: (updates: Partial<RequestConfig>) => void;
  setActiveTab: (tab: 'params' | 'headers' | 'body' | 'auth' | 'info') => void;
  markSaved: (id: string, expectedVersion: number, config: RequestConfig, version: number) => void;
  openRequestModal: () => void;
  closeRequestModal: () => void;
}

export const useRequestEditorStore = create<RequestEditorStore>((set) => ({
  activeRequestId: null,
  version: null,
  config: defaultRequestConfig(),
  activeTab: 'params',
  isDirty: false,
  requestModalOpen: false,

  setActiveRequest: (id, config, version) =>
    set({
      activeRequestId: id,
      version,
      config,
      isDirty: false,
    }),

  updateConfig: (updates) =>
    set((state) => ({
      config: { ...state.config, ...updates },
      isDirty: true,
    })),

  setActiveTab: (tab) => set({ activeTab: tab }),
  markSaved: (id, expectedVersion, config, version) =>
    set((state) => {
      if (state.activeRequestId !== id || state.version !== expectedVersion) return state;
      return { version, isDirty: state.config !== config };
    }),
  openRequestModal: () => set({ requestModalOpen: true }),
  closeRequestModal: () => set({ requestModalOpen: false }),
}));
