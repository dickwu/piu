import type { BeforeMount } from '@monaco-editor/react';

export const defineEditorThemes: BeforeMount = ({ editor }) => {
  for (const mode of ['light', 'dark']) {
    const dark = mode === 'dark';
    const background = dark ? '#231f1c' : '#fffdf9';
    const foreground = dark ? '#f5efe8' : '#1f1a17';
    const accent = dark ? '#f26b42' : '#c73f1e';
    const muted = dark ? '#aba095' : '#75685e';
    editor.defineTheme(`piu-${mode}`, {
      base: dark ? 'vs-dark' : 'vs',
      inherit: true,
      rules: [
        { token: 'string.key.json', foreground: dark ? 'ffad87' : 'a23418' },
        { token: 'string.value.json', foreground: dark ? '86dbaf' : '146b47' },
        { token: 'number', foreground: dark ? 'ffbd62' : '905400' },
        { token: 'keyword', foreground: dark ? 'd2a0f9' : '783895' },
        { token: 'comment', foreground: muted.slice(1) },
        { token: 'delimiter', foreground: foreground.slice(1) },
      ],
      colors: {
        'editor.background': background,
        'editor.foreground': foreground,
        'editorCursor.foreground': accent,
        'editorLineNumber.foreground': muted,
        'editor.selectionBackground': accent + '40',
        'editor.inactiveSelectionBackground': accent + '25',
        'editor.selectionHighlightBackground': accent + '20',
        'editorIndentGuide.background1': muted + '40',
        'editorIndentGuide.activeBackground1': muted,
        'editorWidget.background': background,
        'editorWidget.foreground': foreground,
        'editorSuggestWidget.selectedBackground': dark ? '#432b22' : '#fbe9e1',
        'editorError.foreground': dark ? '#ff8181' : '#b52735',
        'focusBorder': accent,
      },
    });
  }
};
