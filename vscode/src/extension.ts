// extension.ts — a PDF viewer and nothing else: no sidebar, no settings, nothing runs until a PDF is opened.
import * as vscode from 'vscode';
import { PdfViewProvider } from './pdfView';

export function activate(context: vscode.ExtensionContext): void { context.subscriptions.push(PdfViewProvider.register(context)); }
export function deactivate(): void { /* nothing is left running */ }
