'use client';

import { App, Modal, Button, Flex, Tag } from 'antd';
import { CheckOutlined, ClockCircleOutlined } from '@ant-design/icons';
import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { HookArrayPickEvent } from '../types';

const AUTO_CANCEL_SECONDS = 60;

function formatValue(val: unknown): string {
  if (val === null || val === undefined) return 'null';
  if (typeof val === 'object') {
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }
  return String(val);
}

function extractField(item: unknown, fieldPath: string): unknown {
  if (item === null || item === undefined) return item;
  const parts = fieldPath.split('.');
  let current: unknown = item;
  for (const part of parts) {
    if (current === null || current === undefined || typeof current !== 'object') return undefined;
    current = (current as Record<string, unknown>)[part];
  }
  return current;
}

export function ArrayPickerModal() {
  const { message } = App.useApp();

  const [event, setEvent] = useState<HookArrayPickEvent | null>(null);
  const [selectedIndex, setSelectedIndex] = useState<number | null>(null);
  const [countdown, setCountdown] = useState(AUTO_CANCEL_SECONDS);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    const unlisten = listen<HookArrayPickEvent>('hook-array-pick', (e) => {
      setEvent(e.payload);
      setSelectedIndex(null);
      setCountdown(AUTO_CANCEL_SECONDS);
    });

    return () => {
      void unlisten.then((dispose) => dispose());
    };
  }, []);

  const handleCancel = useCallback(async () => {
    if (!event) return;
    try {
      await invoke('cancel_hook_pick', { pickId: event.pick_id });
    } catch {
      // silently ignore if already cancelled
    }
    setEvent(null);
    setSelectedIndex(null);
  }, [event]);

  useEffect(() => {
    if (!event) return;
    let remaining = AUTO_CANCEL_SECONDS;
    const timer = setInterval(() => {
      remaining -= 1;
      setCountdown(remaining);
      if (remaining === 0) {
        clearInterval(timer);
        void handleCancel();
      }
    }, 1000);
    return () => clearInterval(timer);
  }, [event, handleCancel]);

  const handleSelect = useCallback(async () => {
    if (!event || selectedIndex === null) return;
    setSubmitting(true);
    try {
      await invoke('resolve_hook_pick', {
        input: { pick_id: event.pick_id, selected_index: selectedIndex },
      });
      setEvent(null);
      setSelectedIndex(null);
    } catch (err) {
      message.error(`Failed to select value: ${err}`);
    } finally {
      setSubmitting(false);
    }
  }, [event, selectedIndex, message]);

  if (!event) return null;

  return (
    <Modal
      title="Select Value"
      open={event !== null}
      onCancel={handleCancel}
      destroyOnHidden
      width={560}
      footer={
        <Flex justify="space-between" align="center">
          <Flex align="center" gap={6} style={{ color: 'var(--text-tertiary)', fontSize: 11 }}>
            <ClockCircleOutlined />
            <span>Auto-cancel in {countdown}s</span>
          </Flex>
          <Flex gap={8}>
            <Button onClick={handleCancel}>Cancel</Button>
            <Button
              type="primary"
              disabled={selectedIndex === null}
              loading={submitting}
              onClick={handleSelect}
            >
              Use Selected
            </Button>
          </Flex>
        </Flex>
      }
    >
      <div style={{ marginBottom: 12 }}>
        <span style={{ color: 'var(--text-tertiary)', fontSize: 12 }}>
          Field: <code style={{ fontFamily: 'var(--font-code)' }}>{event.field_path}</code>
          {' \u2014 '}
          {event.items.length} item{event.items.length !== 1 ? 's' : ''}
        </span>
      </div>

      <Flex
        vertical
        gap={8}
        style={{ maxHeight: 400, overflow: 'auto', paddingRight: 4 }}
      >
        {event.items.map((item, idx) => {
          const isSelected = selectedIndex === idx;
          const extractedValue = extractField(item, event.field_path);

          return (
            <div
              key={idx}
              onClick={() => setSelectedIndex(idx)}
              style={{
                padding: '10px 12px',
                borderRadius: 6,
                border: isSelected
                  ? '1.5px solid var(--accent)'
                  : '1px solid var(--border)',
                background: isSelected
                  ? 'var(--accent-subtle)'
                  : 'var(--bg-surface)',
                cursor: 'pointer',
                transition: 'border-color 0.15s, background 0.15s',
                position: 'relative',
              }}
            >
              {isSelected && (
                <CheckOutlined
                  style={{
                    position: 'absolute',
                    top: 8,
                    right: 8,
                    color: 'var(--accent)',
                    fontSize: 14,
                  }}
                />
              )}

              <Flex vertical gap={4}>
                <Flex align="center" gap={6}>
                  <Tag
                    style={{
                      color: 'var(--accent)',
                      background: 'var(--accent-subtle)',
                      fontSize: 10,
                      lineHeight: '16px',
                      padding: '0 4px',
                      margin: 0,
                    }}
                  >
                    #{idx}
                  </Tag>
                  {extractedValue !== undefined && (
                    <span
                      style={{
                        fontFamily: 'var(--font-code)',
                        fontSize: 12,
                        fontWeight: 600,
                        color: isSelected ? 'var(--accent)' : 'var(--text-primary)',
                      }}
                    >
                      {formatValue(extractedValue)}
                    </span>
                  )}
                </Flex>

                <pre
                  style={{
                    fontFamily: 'var(--font-code)',
                    fontSize: 10,
                    color: 'var(--text-tertiary)',
                    margin: 0,
                    whiteSpace: 'pre-wrap',
                    wordBreak: 'break-all',
                    maxHeight: 100,
                    overflow: 'auto',
                  }}
                >
                  {formatValue(item)}
                </pre>
              </Flex>
            </div>
          );
        })}
      </Flex>
    </Modal>
  );
}
