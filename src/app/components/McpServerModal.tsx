'use client';

import { App, Modal, InputNumber, Button } from 'antd';
import {
  CopyOutlined,
  PlayCircleOutlined,
  PoweroffOutlined,
  LinkOutlined,
  CloseCircleOutlined,
  CheckCircleOutlined,
  CloseOutlined,
  LoadingOutlined,
} from '@ant-design/icons';
import { useId, useState, useEffect, useCallback, useMemo } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';

interface McpStatus {
  running: boolean;
  port?: number;
  url?: string;
  has_api_key?: boolean;
}

interface CommandOutput {
  success: boolean;
  stdout: string;
  stderr: string;
  exit_code: number | null;
}

interface McpServerModalProps {
  open: boolean;
  onClose: () => void;
}

const DEFAULT_PORT = 3333;

const preStyle: React.CSSProperties = {
  background: 'var(--bg-primary)',
  border: '1px solid var(--border)',
  borderRadius: 6,
  padding: '12px 36px 12px 12px',
  margin: 0,
  fontSize: 12,
  lineHeight: 1.6,
  fontFamily: 'var(--font-code)',
  color: 'var(--text-primary)',
  overflowX: 'auto',
};

const copyBtnStyle: React.CSSProperties = {
  position: 'absolute',
  top: 4,
  right: 4,
  color: 'var(--text-tertiary)',
};

const sectionLabel: React.CSSProperties = {
  fontWeight: 600,
  fontSize: 14,
  marginBottom: 8,
  color: 'var(--text-primary)',
};

export function McpServerModal({ open, onClose }: McpServerModalProps) {
  const { message } = App.useApp();

  const [status, setStatus] = useState<McpStatus>({ running: false });
  const formId = useId();
  const [port, setPort] = useState(DEFAULT_PORT);
  const [loading, setLoading] = useState(false);
  const [claudeRunning, setClaudeRunning] = useState(false);
  const [claudeResult, setClaudeResult] = useState<
    { type: 'success'; text: string } | { type: 'error'; text: string } | null
  >(null);

  const refreshStatus = useCallback(async () => {
    try {
      const s = await invoke<McpStatus>('get_mcp_server_status');
      setStatus(s);
      if (s.running && s.port) {
        setPort(s.port);
      }
    } catch {
      setStatus({ running: false });
    }
  }, []);

  useEffect(() => {
    if (open) {
      refreshStatus();
      setClaudeResult(null);
    }
  }, [open, refreshStatus]);

  const serverUrl = status.running && status.url
    ? status.url
    : `http://localhost:${port}/mcp`;

  const cursorConfig = useMemo(
    () =>
      JSON.stringify(
        { mcpServers: { piu: { url: serverUrl } } },
        null,
        4,
      ),
    [serverUrl],
  );

  const claudeCommand = useMemo(
    () => `claude mcp add --transport http piu ${serverUrl}`,
    [serverUrl],
  );

  const handleStart = useCallback(async () => {
    setLoading(true);
    try {
      await invoke<string>('start_mcp_server', { port, apiKey: null });
      await refreshStatus();
      message.success('MCP server started');
    } catch (error) {
      message.error(`${error}`);
    } finally {
      setLoading(false);
    }
  }, [port, refreshStatus, message]);

  const handleStop = useCallback(async () => {
    setLoading(true);
    try {
      await invoke('stop_mcp_server');
      setStatus({ running: false });
      message.success('MCP server stopped');
    } catch (error) {
      message.error(`${error}`);
    } finally {
      setLoading(false);
    }
  }, [message]);

  const copyText = useCallback(
    async (text: string, label: string) => {
      await navigator.clipboard.writeText(text);
      message.success(`${label} copied`);
    },
    [message],
  );

  const handleCursorInstall = useCallback(async () => {
    try {
      const config = btoa(JSON.stringify({ url: serverUrl }));
      const installUrl = `https://cursor.com/en/install-mcp?name=piu&config=${encodeURIComponent(config)}`;
      await openUrl(installUrl);
    } catch (error) {
      message.error(`Failed to open Cursor: ${error}`);
    }
  }, [serverUrl, message]);

  const handleRunClaude = useCallback(async () => {
    setClaudeRunning(true);
    setClaudeResult(null);
    try {
      const output = await invoke<CommandOutput>('run_claude_mcp_install', {
        url: serverUrl,
      });
      if (output.success) {
        const text = (output.stdout || 'Piu MCP server added to Claude Code').trim();
        setClaudeResult({ type: 'success', text });
      } else {
        const text = (output.stderr || output.stdout || `Exit code ${output.exit_code}`).trim();
        setClaudeResult({ type: 'error', text });
      }
    } catch (error) {
      setClaudeResult({ type: 'error', text: `${error}` });
    } finally {
      setClaudeRunning(false);
    }
  }, [serverUrl]);

  return (
    <Modal
      title="MCP Server Management"
      open={open}
      onCancel={onClose}
      footer={null}
      width={480}
      destroyOnHidden
    >
      <div style={{ display: 'flex', flexDirection: 'column', gap: 16, paddingTop: 8 }}>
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
                background: status.running ? 'var(--success)' : 'var(--text-tertiary)',
                display: 'inline-block',
              }}
            />
            <span style={{ fontSize: 13, fontWeight: 600, color: 'var(--text-primary)' }}>
              Status: {status.running ? 'Running' : 'Stopped'}
            </span>
          </span>
          <CloseCircleOutlined
            style={{
              color: 'var(--text-tertiary)',
              cursor: status.running ? 'pointer' : 'default',
              opacity: status.running ? 1 : 0.4,
              fontSize: 14,
            }}
            onClick={status.running ? handleStop : undefined}
          />
        </div>

        {/* Server Port */}
        {!status.running && (
          <div>
            <label htmlFor={`${formId}-server-port`} style={{ display: 'block', fontSize: 12, color: 'var(--text-secondary)', marginBottom: 6 }}>
              Server Port
            </label>
            <InputNumber
              id={`${formId}-server-port`}
              value={port}
              onChange={(v) => v && setPort(v)}
              min={1024}
              max={65535}
              style={{ width: '100%' }}
            />
          </div>
        )}

        {/* Start / Stop */}
        <Button
          type="primary"
          block
          size="large"
          icon={<PoweroffOutlined />}
          onClick={status.running ? handleStop : handleStart}
          loading={loading}
          danger={status.running}
        >
          {status.running ? 'Stop MCP Server' : 'Start MCP Server'}
        </Button>

        {/* Cursor */}
        <div>
          <div style={sectionLabel}>Cursor</div>
          <div style={{ position: 'relative' }}>
            <pre style={{ ...preStyle, whiteSpace: 'pre' }}>{cursorConfig}</pre>
            <Button
              type="text"
              size="small"
              icon={<CopyOutlined />}
              onClick={() => copyText(cursorConfig, 'Config')}
              style={copyBtnStyle}
            />
          </div>
          <Button
            block
            icon={<LinkOutlined />}
            onClick={handleCursorInstall}
            type="primary"
            style={{ marginTop: 8 }}
          >
            Quick Install in Cursor
          </Button>
        </div>

        {/* Claude Code */}
        <div>
          <div style={sectionLabel}>Claude Code</div>
          <div style={{ position: 'relative' }}>
            <pre style={{ ...preStyle, whiteSpace: 'pre-wrap', wordBreak: 'break-all' }}>
              {claudeCommand}
            </pre>
            <Button
              type="text"
              size="small"
              icon={<CopyOutlined />}
              onClick={() => copyText(claudeCommand, 'Command')}
              style={copyBtnStyle}
            />
          </div>
          <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
            <Button
              icon={claudeRunning ? <LoadingOutlined /> : <PlayCircleOutlined />}
              onClick={handleRunClaude}
              loading={false}
              disabled={claudeRunning}
              type="primary"
              style={{ flex: 1 }}
            >
              {claudeRunning ? 'Running...' : 'Run for Claude'}
            </Button>
            <Button
              icon={<CopyOutlined />}
              onClick={() => copyText(claudeCommand, 'Command')}
            >
              Copy
            </Button>
          </div>

          {/* Command output */}
          {claudeResult && (
            <div
              style={{
                marginTop: 8,
                padding: '8px 12px',
                borderRadius: 6,
                border: `1px solid ${claudeResult.type === 'success' ? 'var(--success-border)' : 'var(--error-border)'}`,
                background: claudeResult.type === 'success' ? 'var(--success-subtle)' : 'var(--error-subtle)',
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'flex-start',
                  justifyContent: 'space-between',
                  gap: 8,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'flex-start', gap: 6, flex: 1, minWidth: 0 }}>
                  {claudeResult.type === 'success' ? (
                    <CheckCircleOutlined style={{ color: 'var(--success)', marginTop: 2, flexShrink: 0 }} />
                  ) : (
                    <CloseCircleOutlined style={{ color: 'var(--error)', marginTop: 2, flexShrink: 0 }} />
                  )}
                  <pre
                    style={{
                      margin: 0,
                      fontSize: 11,
                      lineHeight: 1.5,
                      fontFamily: 'var(--font-code)',
                      color: claudeResult.type === 'success' ? 'var(--success)' : 'var(--error)',
                      whiteSpace: 'pre-wrap',
                      wordBreak: 'break-word',
                      flex: 1,
                      minWidth: 0,
                    }}
                  >
                    {claudeResult.text}
                  </pre>
                </div>
                <CloseOutlined
                  style={{
                    color: 'var(--text-tertiary)',
                    cursor: 'pointer',
                    fontSize: 10,
                    marginTop: 2,
                    flexShrink: 0,
                  }}
                  onClick={() => setClaudeResult(null)}
                />
              </div>
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
