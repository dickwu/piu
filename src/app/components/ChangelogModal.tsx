'use client';

import { Modal, Flex, Tag, Empty, Spin } from 'antd';
import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ChangelogEntry } from '../types';

interface ChangelogModalProps {
  open: boolean;
  onClose: () => void;
}

const TYPE_COLORS: Record<string, string> = {
  project: 'var(--accent)',
  collection: 'var(--info)',
  request: 'var(--success)',
  environment: 'var(--method-patch)',
};

function formatDate(timestamp: number): string {
  return new Date(timestamp).toLocaleString();
}

export function ChangelogModal({ open, onClose }: ChangelogModalProps) {
  const [entries, setEntries] = useState<ChangelogEntry[]>([]);
  const [loading, setLoading] = useState(false);

  const loadChangelog = useCallback(async () => {
    setLoading(true);
    try {
      const result = await invoke<ChangelogEntry[]>('get_changelog', {
        input: { limit: 100, offset: 0 },
      });
      setEntries(result);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (open) {
      loadChangelog();
    }
  }, [open, loadChangelog]);

  return (
    <Modal
      title="Changelog"
      open={open}
      onCancel={onClose}
      footer={null}
      width={700}
      destroyOnHidden
    >
      {loading ? (
        <Flex justify="center" style={{ padding: 40 }}>
          <Spin />
        </Flex>
      ) : entries.length === 0 ? (
        <Empty description="No changes recorded yet" />
      ) : (
        <Flex
          vertical
          className="animate-fade-in"
          style={{ maxHeight: 500, overflow: 'auto' }}
        >
          {entries.map((entry) => (
            <div
              key={entry.id}
              style={{
                padding: '12px 0',
                borderBottom: '1px solid var(--border)',
              }}
            >
              <Flex align="center" gap={8}>
                <Tag style={{
                  color: TYPE_COLORS[entry.entity_type] ?? 'var(--text-secondary)',
                  background: 'color-mix(in srgb, currentColor 10%, transparent)',
                }}>
                  {entry.entity_type}
                </Tag>
                <span>{entry.entity_name}</span>
                <Tag>v{entry.version}</Tag>
              </Flex>
              <div style={{ marginTop: 4 }}>{entry.summary}</div>
              <div
                className="text-xs"
                style={{
                  color: 'var(--text-tertiary)',
                  fontFamily: 'var(--font-code)',
                  marginTop: 2,
                }}
              >
                {formatDate(entry.created_at)}
              </div>
            </div>
          ))}
        </Flex>
      )}
    </Modal>
  );
}
