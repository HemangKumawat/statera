import { AR_MESSAGES } from './ar';
import { DE_MESSAGES } from './de';
import { EN_MESSAGES, type MessageKey } from './en';
import { HI_MESSAGES } from './hi';

export type LocaleCode = 'en' | 'de' | 'hi' | 'ar';

export interface LocaleMeta {
  code: LocaleCode;
  label: string;
  dir: 'ltr' | 'rtl';
}

export const SUPPORTED_LOCALES: readonly LocaleMeta[] = [
  { code: 'en', label: 'EN', dir: 'ltr' },
  { code: 'de', label: 'DE', dir: 'ltr' },
  { code: 'hi', label: 'हिं', dir: 'ltr' },
  { code: 'ar', label: 'عر', dir: 'rtl' },
] as const;

const PACKS: Record<LocaleCode, Record<MessageKey, string>> = {
  en: EN_MESSAGES,
  de: DE_MESSAGES,
  hi: HI_MESSAGES,
  ar: AR_MESSAGES,
};

export function isLocaleCode(raw: string | null | undefined): raw is LocaleCode {
  return raw === 'en' || raw === 'de' || raw === 'hi' || raw === 'ar';
}

export function localeDir(locale: LocaleCode): 'ltr' | 'rtl' {
  return locale === 'ar' ? 'rtl' : 'ltr';
}

export function t(
  locale: LocaleCode,
  key: MessageKey,
  vars?: Record<string, string | number>
): string {
  const template = PACKS[locale][key] ?? EN_MESSAGES[key];
  if (!vars) return template;
  return template.replace(/\{(\w+)\}/g, (_, k: string) =>
    vars[k] !== undefined ? String(vars[k]) : `{${k}}`
  );
}

export type { MessageKey };
