export type MailBucket =
  | 'screener'
  | 'imbox'
  | 'the_feed'
  | 'paper_trail'
  | 'probable_spam'
  | 'spam';

export type CalmWorkflowFlag = 'none' | 'reply_later' | 'set_aside' | 'bubble_up';

export type CalmFilter = 'all' | MailBucket | 'reply_later' | 'set_aside' | 'bubble_up';

export interface CalmMailStateRow {
  message_id: number;
  company_id: number;
  contact_id: number;
  sender_key: string;
  bucket: MailBucket;
  workflow_flag: CalmWorkflowFlag;
  bubble_up_at: string;
  gobd_preserved: boolean;
  updated_at: string;
}

export interface CalmSenderRuleRow {
  company_id: number;
  sender_key: string;
  rule: 'unscreened' | 'allow_imbox' | 'allow_feed' | 'allow_paper_trail' | 'human_blocked_spam';
  decided_by: string;
  updated_at: string;
}

export interface CalmMailCounts {
  screener: number;
  imbox: number;
  the_feed: number;
  paper_trail: number;
  probable_spam: number;
  spam: number;
  reply_later: number;
  set_aside: number;
  bubble_up: number;
}

export interface CalmMailSummaryResponse {
  ok: boolean;
  mail_rev: number;
  counts: CalmMailCounts;
  states: CalmMailStateRow[];
  sender_rules: CalmSenderRuleRow[];
  image_allowed_senders?: string[];
}
