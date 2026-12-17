export interface MeetingListItem {
  id: number;
  company_id: number;
  title: string;
  occurred_at: string;
  duration_mins: number;
  external_source: string;
  summary: string;
  tags: string[];
  is_private: boolean;
  archived: boolean;
  recap_sent_at: string | null;
  overall_score: number | null;
  open_promises: number;
  participant_count: number;
  unmatched_speakers: number;
}

export interface MeetingParticipantRow {
  id: number;
  meeting_id: number;
  contact_id: number | null;
  contact_name: string | null;
  contact_email: string | null;
  display_name: string;
  email_lower: string;
  role: string;
  talk_pct: number;
  utterances: number;
}

export interface MeetingPromiseRow {
  id: number;
  company_id: number;
  meeting_id: number | null;
  meeting_title: string | null;
  contact_id: number | null;
  contact_name: string | null;
  direction: 'i_owe' | 'they_owe';
  owner_name: string;
  text: string;
  status: 'open' | 'snoozed' | 'done' | 'dropped';
  due_date: string;
  snooze_until: string;
  days_overdue: number;
  days_open: number;
  created_at: string;
  completed_at: string | null;
}

export interface MeetingScorecardRow {
  meeting_id: number;
  overall: number;
  price_discussed: boolean;
  next_step_locked: boolean;
  next_step_date: string;
  talk_ratio_self_pct: number;
  hesitations: string[];
  coaching: string;
}

export interface MeetingDetail {
  id: number;
  company_id: number;
  title: string;
  occurred_at: string;
  duration_mins: number;
  external_source: string;
  external_id: string;
  transcript: string;
  summary: string;
  decisions: string[];
  topics: string[];
  tags: string[];
  is_private: boolean;
  archived: boolean;
  recap_sent_at: string | null;
  participants: MeetingParticipantRow[];
  promises: MeetingPromiseRow[];
  scorecard: MeetingScorecardRow | null;
}

export interface RecapSettingsRow {
  company_id: number;
  review_mode: boolean;
  client_sending: boolean;
  sender_name: string;
  template_text: string;
}

export interface DailyBriefPayload {
  today_iso: string;
  overdue_i_owe: MeetingPromiseRow[];
  waiting_they_owe: MeetingPromiseRow[];
  todays_meetings: MeetingListItem[];
  due_today_promises: MeetingPromiseRow[];
  open_deals_count: number;
  open_deals_value_minor: number;
  private_excluded_count: number;
}

export interface WeeklyDigestPayload {
  window_days: number;
  meetings_held: number;
  avg_scorecard: number;
  promises_completed_7d: number;
  open_i_owe: number;
  open_they_owe: number;
  unmatched_speakers_total: number;
  top_topics: string[];
  recent_decisions: string[];
}

export interface MeetingAskHit {
  meeting_id: number;
  meeting_title: string;
  occurred_at: string;
  chunk_index: number;
  snippet: string;
  score: number;
}

export interface IntroHopResolved {
  from_contact_id: number;
  from_name: string;
  to_contact_id: number;
  to_name: string;
  strength: number;
  shared_meetings: number;
  sample_meeting_title: string;
}

export interface IntroPathResolved {
  from_contact_id: number;
  from_name: string;
  to_contact_id: number;
  to_name: string;
  total_warmth: number;
  hops: IntroHopResolved[];
}

export interface MeetingContactChoice {
  id: number;
  name: string;
  email: string;
  global_dnd: boolean;
}

export interface MeetingsOverviewPayload {
  ok: boolean;
  daily_brief: DailyBriefPayload;
  weekly_digest: WeeklyDigestPayload;
  recap_settings: RecapSettingsRow;
  smtp_live: boolean;
  meetings: MeetingListItem[];
  promises: MeetingPromiseRow[];
  contacts: MeetingContactChoice[];
}
