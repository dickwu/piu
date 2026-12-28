'use client';

import { App, Modal, InputNumber, Input, Button, Select, Tabs } from 'antd';
import {
  CopyOutlined,
  PoweroffOutlined,
  SyncOutlined,
  CloseCircleOutlined,
  CheckCircleOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { useId, useState, useEffect, useCallback } from 'react';
import { useSyncStore } from '../stores/syncStore';
import { useProjectStore } from '../stores/projectStore';
import { useCollectionStore } from '../stores/collectionStore';
import { useEnvironmentStore } from '../stores/environmentStore';
import type { SyncResult } from '../types';

interface SyncServerModalProps {
  open: boolean;
  onClose: () => void;
}

const DEFAULT_PORT = 4444;

function generateJoinKey(): string {
  const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789';
  const array = new Uint8Array(16);
  crypto.getRandomValues(array);
  return Array.from(array, (byte) => chars.charAt(byte % chars.length)).join('');
}

const labelStyle: React.CSSProperties = {
  display: 'block',
  fontSize: 12,
  color: 'var(--text-secondary)',
  marginBottom: 6,
};

function HostPanel() {
  const { message } = App.useApp();
  const { serverStatus, startServer, stopServer, refreshServerStatus } = useSyncStore();
  const { projects, activeProjectId } = useProjectStore();

  const formId = useId();
  const [port, setPort] = useState(DEFAULT_PORT);
  const [joinKey, setJoinKey] = useState(() => generateJoinKey());
  const [projectId, setProjectId] = useState<string | undefined>(activeProjectId ?? undefined);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (serverStatus.running && serverStatus.port) {
      setPort(serverStatus.port);
    }
    if (serverStatus.running && serverStatus.join_key) {
      setJoinKey(serverStatus.join_key);
    }
    if (serverStatus.running && serverStatus.project_id) {
      setProjectId(serverStatus.project_id);
    }
  }, [serverStatus]);

  const handleStart = useCallback(async () => {
    if (!projectId) {
      message.warning('Select a project to sync');
      return;
    }
    setLoading(true);
    try {
      await startServer(port, joinKey, projectId);
      message.success('Sync server started');
    } catch (error) {
      message.error(`${error}`);
    } finally {
      setLoading(false);
    }
  }, [port, joinKey, projectId, startServer, message]);

  const handleStop = useCallback(async () => {
    setLoading(true);
    try {
      await stopServer();
      message.success('Sync server stopped');
    } catch (error) {
      message.error(`${error}`);
    } finally {
      setLoading(false);
      await refreshServerStatus();
    }
  }, [stopServer, refreshServerStatus, message]);

  const copyText = useCallback(
    async (text: string, label: string) => {
      await navigator.clipboard.writeText(text);
      message.success(`${label} copied`);
    },
    [message],
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      {/* Status pill */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '8px 12px',
          borderRadius: 6,
          border: '1px solid var(--border)',
          background: 'var(--bg-tertiary)',
        }}
      >
        <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <span
            style={{
              width: 8,
              height: 8,
              borderRadius: '50%',
              background: serverStatus.running ? 'var(--info)' : 'var(--text-tertiary)',
              display: 'inline-block',
            }}
          />
          <span style={{ fontSize: 13, fontWeight: 600, color: 'var(--text-primary)' }}>
            Status: {serverStatus.running ? 'Hosting' : 'Stopped'}
          </span>
        </span>
        <CloseCircleOutlined
          style={{
            color: 'var(--text-tertiary)',
            cursor: serverStatus.running ? 'pointer' : 'default',
            opacity: serverStatus.running ? 1 : 0.4,
            fontSize: 14,
          }}
          onClick={serverStatus.running ? handleStop : undefined}
        />
      </div>

      {/* Config fields — only when stopped */}
      {!serverStatus.running && (
        <>
          <div>
            <label htmlFor={`${formId}-port`} style={labelStyle}>Port</label>
            <InputNumber
              id={`${formId}-port`}
              value={port}
              onChange={(v) => v && setPort(v)}
              min={1024}
              max={65535}
              style={{ width: '100%' }}
            />
          </div>

          <div>
            <label htmlFor={`${formId}-join-key`} style={labelStyle}>Join Key</label>
            <div style={{ display: 'flex', gap: 8 }}>
              <Input.Password
                id={`${formId}-join-key`}
                value={joinKey}
                onChange={(e) => setJoinKey(e.target.value)}
                style={{ flex: 1 }}
              />
              <Button
                icon={<ReloadOutlined />}
                onClick={() => setJoinKey(generateJoinKey())}
                title="Generate new key"
              />
            </div>
          </div>

          <div>
            <label htmlFor={`${formId}-project`} style={labelStyle}>Project</label>
            <Select
              id={`${formId}-project`}
              value={projectId}
              onChange={setProjectId}
              placeholder="Select project"
              style={{ width: '100%' }}
              options={projects.map((p) => ({ label: p.name, value: p.id }))}
            />
          </div>
        </>
      )}

      {/* Start / Stop */}
      <Button
        type="primary"
        block
        size="large"
        icon={<PoweroffOutlined />}
        onClick={serverStatus.running ? handleStop : handleStart}
        loading={loading}
        danger={serverStatus.running}
      >
        {serverStatus.running ? 'Stop Sync Server' : 'Start Sync Server'}
      </Button>

      {/* Share details card — when running */}
      {serverStatus.running && (
        <div
          style={{
            padding: '12px 16px',
            borderRadius: 6,
            border: '1px solid var(--border)',
            background: 'var(--bg-primary)',
          }}
        >
          <div style={{ fontSize: 13, fontWeight: 600, color: 'var(--text-primary)', marginBottom: 12 }}>
            Share these with the other Piu
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, fontSize: 12 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Port</span>
              <span style={{ color: 'var(--text-primary)', fontFamily: 'var(--font-code)' }}>{port}</span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Join Key</span>
              <span style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                <span style={{ color: 'var(--text-primary)', fontFamily: 'var(--font-code)' }}>{joinKey}</span>
                <CopyOutlined
                  style={{ color: 'var(--text-tertiary)', cursor: 'pointer', fontSize: 11 }}
                  onClick={() => copyText(joinKey, 'Join key')}
                />
              </span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Your IP</span>
              <span style={{ color: 'var(--text-secondary)', fontFamily: 'var(--font-code)', fontSize: 11 }}>
                (check your network settings)
              </span>
            </div>
          </div>
        </div>
      )}

      {serverStatus.running && (
        <div
          style={{
            padding: '8px 12px',
            borderRadius: 6,
            border: '1px solid var(--info-border)',
            background: 'var(--info-subtle)',
            fontSize: 11,
            color: 'var(--text-secondary)',
            lineHeight: 1.5,
          }}
        >
          Listening on all interfaces (0.0.0.0:{port}). Other Piu instances on your LAN can connect using your machine&apos;s IP address.
        </div>
      )}
    </div>
  );
}

function ConnectPanel() {
  const { message } = App.useApp();
  const { connecting, lastResult, connect, clone } = useSyncStore();
  const { projects, activeProjectId, loadProjects, setActiveProject } = useProjectStore();
  const { loadCollections } = useCollectionStore();
  const { loadEnvironments } = useEnvironmentStore();

  const [host, setHost] = useState('');
  const formId = useId();
  const [port, setPort] = useState(DEFAULT_PORT);
  const [joinKey, setJoinKey] = useState('');
  const [projectId, setProjectId] = useState<string | undefined>(activeProjectId ?? undefined);
  const [syncResult, setSyncResult] = useState<SyncResult | null>(lastResult);

  const handleSync = useCallback(async () => {
    if (!host.trim()) {
      message.warning('Enter the host IP address');
      return;
    }
    if (!joinKey.trim()) {
      message.warning('Enter the join key');
      return;
    }
    try {
      if (projectId) {
        // Sync into existing project
        const result = await connect(host.trim(), port, joinKey, projectId);
        setSyncResult(result);
        message.success('Sync completed');
        await loadProjects();
        await loadCollections(projectId);
        await loadEnvironments(projectId);
      } else {
        // Clone from host — create new project
        const cloneResult = await clone(host.trim(), port, joinKey);
        setSyncResult(cloneResult.sync_result);
        message.success(`Cloned project "${cloneResult.project_name}"`);
        await loadProjects();
        await setActiveProject(cloneResult.project_id);
        await loadCollections(cloneResult.project_id);
        await loadEnvironments(cloneResult.project_id);
        setProjectId(cloneResult.project_id);
      }
    } catch (error) {
      message.error(`${error}`);
    }
  }, [host, port, joinKey, projectId, connect, clone, message, loadProjects, loadCollections, loadEnvironments, setActiveProject]);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
      <div>
        <label htmlFor={`${formId}-host-ip`} style={labelStyle}>Host IP</label>
        <Input
          id={`${formId}-host-ip`}
          value={host}
          onChange={(e) => setHost(e.target.value)}
          placeholder="192.168.1.x"
          style={{ fontFamily: 'var(--font-code)' }}
        />
      </div>

      <div>
        <label htmlFor={`${formId}-port`} style={labelStyle}>Port</label>
        <InputNumber
          id={`${formId}-port`}
          value={port}
          onChange={(v) => v && setPort(v)}
          min={1024}
          max={65535}
          style={{ width: '100%' }}
        />
      </div>

      <div>
        <label htmlFor={`${formId}-join-key`} style={labelStyle}>Join Key</label>
        <Input.Password
          id={`${formId}-join-key`}
          value={joinKey}
          onChange={(e) => setJoinKey(e.target.value)}
          placeholder="Paste the join key from host"
        />
      </div>

      <div>
        <label htmlFor={`${formId}-local-project`} style={labelStyle}>Local Project</label>
        <Select
          id={`${formId}-local-project`}
          value={projectId}
          onChange={setProjectId}
          allowClear
          placeholder="Leave empty to create new from host"
          style={{ width: '100%' }}
          options={projects.map((p) => ({ label: p.name, value: p.id }))}
        />
      </div>

      {!projectId && (
        <div
          style={{
            padding: '8px 12px',
            borderRadius: 6,
            border: '1px solid var(--info-border)',
            background: 'var(--info-subtle)',
            fontSize: 11,
            color: 'var(--text-secondary)',
            lineHeight: 1.5,
          }}
        >
          A new project will be created using the host&apos;s project name.
        </div>
      )}

      <Button
        type="primary"
        block
        size="large"
        icon={<SyncOutlined spin={connecting} />}
        onClick={handleSync}
        loading={connecting}
      >
        {connecting ? 'Syncing...' : projectId ? 'Sync Now' : 'Clone from Host'}
      </Button>

      {/* Result display */}
      {syncResult && (
        <div
          style={{
            padding: '12px 16px',
            borderRadius: 6,
            border: `1px solid ${syncResult.errors.length > 0 ? 'var(--error-border)' : 'var(--success-border)'}`,
            background: syncResult.errors.length > 0 ? 'var(--error-subtle)' : 'var(--success-subtle)',
          }}
        >
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 6,
              marginBottom: 8,
              fontSize: 13,
              fontWeight: 600,
              color: syncResult.errors.length > 0 ? 'var(--error)' : 'var(--success)',
            }}
          >
            <CheckCircleOutlined />
            Sync Complete
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, fontSize: 12 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Pulled (new)</span>
              <span style={{ color: 'var(--text-primary)' }}>{syncResult.pulled_created}</span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Pulled (updated)</span>
              <span style={{ color: 'var(--text-primary)' }}>{syncResult.pulled_updated}</span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Pushed</span>
              <span style={{ color: 'var(--text-primary)' }}>{syncResult.pushed}</span>
            </div>
            <div style={{ display: 'flex', justifyContent: 'space-between' }}>
              <span style={{ color: 'var(--text-secondary)' }}>Deleted</span>
              <span style={{ color: 'var(--text-primary)' }}>{syncResult.deleted}</span>
            </div>
            {syncResult.errors.length > 0 && (
              <div style={{ marginTop: 4, color: 'var(--error)', fontSize: 11, lineHeight: 1.4 }}>
                {syncResult.errors.map((err, i) => (
                  <div key={i}>{err}</div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export function SyncServerModal({ open, onClose }: SyncServerModalProps) {
  const { refreshServerStatus } = useSyncStore();

  useEffect(() => {
    if (open) {
      refreshServerStatus();
    }
  }, [open, refreshServerStatus]);

  return (
    <Modal
      title="Project Sync"
      open={open}
      onCancel={onClose}
      footer={null}
      width={480}
      destroyOnHidden
    >
      <div style={{ paddingTop: 8 }}>
        <Tabs
          items={[
            { key: 'host', label: 'Host', children: <HostPanel /> },
            { key: 'connect', label: 'Connect', children: <ConnectPanel /> },
          ]}
        />
      </div>
    </Modal>
  );
}
