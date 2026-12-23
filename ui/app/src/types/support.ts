export interface SupportWidgetConfig {
  company_id: number;
  company_name: string;
  public_key: string;
  brand_title: string;
  welcome_message: string;
  accent_color: string;
  theme_mode: string;
  position: string;
  logo_url: string;
  include_paths: string[];
  exclude_paths: string[];
  ai_auto_reply: boolean;
  booking_actions_enabled: boolean;
  support_portal_slug: string;
  custom_domain: string;
  dns_challenge_record: string;
  dns_challenge_token: string;
  dns_verified: boolean;
  portal_enabled: boolean;
  updated_at: string;
}

export interface SupportDeflectionMetrics {
  total_sessions: number;
  ai_resolved_sessions: number;
  escalated_sessions: number;
  active_sessions: number;
  deflection_rate_bps: number;
  open_tickets: number;
  resolved_tickets: number;
  open_unanswered_questions: number;
  kb_docs_count: number;
  per_resolution_saved_cents: number;
  per_seat_saved_cents: number;
}

export interface SupportKbDoc {
  id: number;
  company_id: number;
  source_url: string;
  title: string;
  body_text: string;
  category: string;
  source_kind: string;
  has_embedding: boolean;
  created_at: string;
}

export interface SupportUnanswered {
  id: number;
  company_id: number;
  question_text: string;
  session_id?: number | null;
  hit_count: number;
  status: string;
  promoted_doc_id?: number | null;
  created_at: string;
  updated_at: string;
}

export interface SupportSession {
  id: number;
  company_id: number;
  session_token: string;
  contact_id?: number | null;
  visitor_name: string;
  visitor_email: string;
  visitor_phone: string;
  page_url: string;
  page_title: string;
  status: string;
  escalated_to_human: boolean;
  escalation_reason: string;
  ai_resolved: boolean;
  otp_verified_email: string;
  otp_verified_until: number;
  created_at: string;
  updated_at: string;
}

export interface SupportMessage {
  id: number;
  session_id: number;
  sender_role: string;
  body: string;
  citations_json: string;
  action_taken: string;
  created_at: string;
}

export interface SupportTicket {
  id: number;
  company_id: number;
  ticket_number: string;
  session_id?: number | null;
  contact_id?: number | null;
  requester_email: string;
  requester_name: string;
  subject: string;
  body: string;
  visibility: string;
  status: string;
  priority: string;
  assignee: string;
  resolved_by_ai: boolean;
  created_at: string;
  updated_at: string;
}

export interface SupportTicketReply {
  id: number;
  ticket_id: number;
  author_role: string;
  author_name: string;
  body: string;
  created_at: string;
}

export interface KbEvidenceHit {
  doc_id: number;
  title: string;
  source_kind: string;
  snippet: string;
  score_bps: number;
}

export interface SupportOverviewPayload {
  ok: boolean;
  config: SupportWidgetConfig;
  metrics: SupportDeflectionMetrics;
  kb_docs: SupportKbDoc[];
  unanswered: SupportUnanswered[];
  sessions: SupportSession[];
  tickets: SupportTicket[];
}

export interface AgentAssistResponse {
  ok: boolean;
  assist: {
    mode: string;
    provider: string;
    draft: string;
    suggestions: string[];
    citations: KbEvidenceHit[];
  };
}
