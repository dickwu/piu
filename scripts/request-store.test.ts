import { expect, test } from 'bun:test';
import { useRequestEditorStore } from '../src/app/stores/requestStore';
import { defaultRequestConfig } from '../src/app/types';

test('a late save preserves new edits and never advances another request’s version', () => {
  const editor = useRequestEditorStore.getState;
  editor().setActiveRequest('a', defaultRequestConfig(), 4);
  editor().updateConfig({ description: 'first edit' });
  const snapshot = editor().config;
  editor().updateConfig({ description: 'next edit' });
  editor().markSaved('a', 4, snapshot, 5);
  expect(editor().version).toBe(5);
  expect(editor().config.description).toBe('next edit');
  expect(editor().isDirty).toBe(true);

  editor().markSaved('a', 5, editor().config, 6);
  expect(editor().isDirty).toBe(false);
  editor().markSaved('a', 4, snapshot, 5);
  expect(editor().version).toBe(6);
  editor().setActiveRequest('b', defaultRequestConfig(), 4);
  editor().markSaved('a', 4, snapshot, 5);
  expect(editor().version).toBe(4);
  editor().setActiveRequest(null, defaultRequestConfig(), null);
});
