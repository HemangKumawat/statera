import { ChefHat, Download, FileSpreadsheet, RotateCcw, Search } from 'lucide-react';
import { downloadWithRole } from '../../api';
import {
  type BanquetArchiveFilters,
  DEFAULT_ARCHIVE_FILTERS,
  buildBanquetFilterQuery,
} from './banquetHelpers';

interface Props {
  filters: BanquetArchiveFilters;
  onChange: (next: BanquetArchiveFilters) => void;
  selectedVenue: string;
  filteredCount: number;
  totalCount: number;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function BanquetArchiveBar({
  filters,
  onChange,
  selectedVenue,
  filteredCount,
  totalCount,
  onNotify,
}: Props) {
  const qs = buildBanquetFilterQuery(filters, selectedVenue);
  const xlsxUrl = `/api/v3/export/banquet.xlsx${qs}`;
  const csvUrl = `/api/v3/export/banquet.csv${qs}`;
  const kitchenPrepUrl = `/api/v3/banquet/kitchen-prep.pdf${qs}`;

  const hasFilters = Boolean(
    filters.from || filters.to || filters.includeInactive || filters.stateFilter || filters.searchQuery.trim()
  );

  const patch = (partial: Partial<BanquetArchiveFilters>) => {
    onChange({ ...filters, ...partial });
  };

  return (
    <div
      className="card card-pad"
      style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: '12px 14px' }}
    >
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, alignItems: 'flex-end' }}>
        <div style={{ minWidth: 132 }}>
          <label htmlFor="bq-archive-from" className="field-label">Von</label>
          <input
            id="bq-archive-from"
            type="date"
            className="input num"
            aria-label="Archive filter from date"
            value={filters.from}
            onChange={(e) => patch({ from: e.target.value })}
          />
        </div>
        <div style={{ minWidth: 132 }}>
          <label htmlFor="bq-archive-to" className="field-label">Bis</label>
          <input
            id="bq-archive-to"
            type="date"
            className="input num"
            aria-label="Archive filter to date"
            value={filters.to}
            onChange={(e) => patch({ to: e.target.value })}
          />
        </div>
        <div style={{ minWidth: 145 }}>
          <label htmlFor="bq-archive-state" className="field-label">Status</label>
          <select
            id="bq-archive-state"
            className="select"
            aria-label="Banquet status filter"
            value={filters.stateFilter}
            onChange={(e) => {
              const val = e.target.value;
              const autoInactive = val === 'abgeschlossen' || val === 'storniert' ? true : filters.includeInactive;
              patch({ stateFilter: val, includeInactive: autoInactive });
            }}
          >
            <option value="">Alle</option>
            <option value="anfrage">Anfrage</option>
            <option value="option">Option</option>
            <option value="bestaetigt">Bestätigt</option>
            <option value="abgeschlossen">Abgeschlossen</option>
            <option value="storniert">Storniert</option>
          </select>
        </div>
        <div style={{ flex: 1, minWidth: 200 }}>
          <label htmlFor="bq-archive-search" className="field-label">Suche</label>
          <div style={{ position: 'relative' }}>
            <Search
              size={14}
              style={{ position: 'absolute', insetInlineStart: 10, top: 10, color: 'var(--ink-muted)' }}
            />
            <input
              id="bq-archive-search"
              className="input"
              style={{ paddingInlineStart: 30 }}
              aria-label="Search VA number, client, room, or title"
              placeholder="VA-Nr, Kunde, Raum, Titel…"
              value={filters.searchQuery}
              onChange={(e) => patch({ searchQuery: e.target.value })}
            />
          </div>
        </div>
        <label
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            fontSize: 12.5,
            cursor: 'pointer',
            paddingBlock: 6,
          }}
        >
          <input
            type="checkbox"
            aria-label="Inaktive oder vergangene VAs anzeigen"
            checked={filters.includeInactive}
            onChange={(e) => patch({ includeInactive: e.target.checked })}
          />
          <span>Inaktive / vergangene VAs anzeigen</span>
        </label>
        {hasFilters && (
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => onChange(DEFAULT_ARCHIVE_FILTERS)}
          >
            <RotateCcw size={12} /> Reset
          </button>
        )}
      </div>

      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          flexWrap: 'wrap',
          gap: 8,
          borderTop: '1px solid var(--border)',
          paddingTop: 8,
        }}
      >
        <span className="num" style={{ fontSize: 12, color: 'var(--ink-muted)' }}>
          {filteredCount} von {totalCount} Veranstaltungen
          {selectedVenue !== 'ALL' ? ` · ${selectedVenue}` : ''}
        </span>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void downloadWithRole(xlsxUrl, 'statera-banquet-bookings.xlsx').catch((err) =>
                onNotify(String(err), true)
              )
            }
          >
            <FileSpreadsheet size={13} /> Excel (.xlsx)
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() =>
              void downloadWithRole(csvUrl, 'statera-banquet-bookings.csv').catch((err) =>
                onNotify(String(err), true)
              )
            }
          >
            <Download size={13} /> CSV
          </button>
          <a
            className="btn btn-sm btn-primary"
            href={kitchenPrepUrl}
            target="_blank"
            rel="noreferrer"
          >
            <ChefHat size={13} /> Küchen-Sammelliste PDF
          </a>
        </div>
      </div>
    </div>
  );
}
