import { useEffect, useState } from 'react';
import { parseEurToMinor, postJson } from '../../api';
import { useEscapeKey } from '../../hooks/useEscapeKey';

const EU_ALLERGENS: ReadonlyArray<[string, string]> = [
  ['A', 'Gluten'],
  ['B', 'Krebstiere'],
  ['C', 'Eier'],
  ['D', 'Fisch'],
  ['E', 'Erdnüsse'],
  ['F', 'Soja'],
  ['G', 'Milch/Laktose'],
  ['H', 'Schalenfrüchte'],
  ['I', 'Sellerie'],
  ['J', 'Senf'],
  ['K', 'Sesam'],
  ['L', 'Sulfite'],
  ['M', 'Lupinen'],
  ['N', 'Weichtiere'],
];

const DE_ADDITIVES: ReadonlyArray<[string, string]> = [
  ['1', 'Farbstoff'],
  ['2', 'Konservierungsstoff'],
  ['3', 'Antioxidationsmittel'],
  ['4', 'Geschmacksverstärker'],
  ['5', 'Geschwefelt'],
  ['6', 'Geschwärzt'],
  ['7', 'Gewachst'],
  ['8', 'Phosphat'],
  ['9', 'Süßungsmittel'],
  ['10', 'Phenylalanin'],
  ['11', 'Koffein'],
  ['12', 'Chinin'],
  ['13', 'Taurin'],
  ['14', 'Nitritpökelsalz'],
  ['15', 'Milcheiweiß'],
];

const DIETARY_TAGS = ['vegan', 'vegetarian', 'halal', 'gluten_free'] as const;

interface Props {
  open: boolean;
  venueOptions: string[];
  onClose: () => void;
  onRefresh: () => Promise<void>;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function PosAddMenuModal({ open, venueOptions, onClose, onRefresh, onNotify }: Props) {
  const [mVenue, setMVenue] = useState(venueOptions[0] ?? 'Main Venue');
  const [mCat, setMCat] = useState('Hauptgang');
  const [nameDe, setNameDe] = useState('');
  const [nameEn, setNameEn] = useState('');
  const [descDe, setDescDe] = useState('');
  const [descEn, setDescEn] = useState('');
  const [mPrice, setMPrice] = useState('24.90');
  const [mDining, setMDining] = useState<'dine_in' | 'takeaway'>('takeaway');
  const [allergens, setAllergens] = useState<string[]>([]);
  const [additives, setAdditives] = useState<string[]>([]);
  const [dietary, setDietary] = useState<string[]>([]);
  const [saving, setSaving] = useState(false);

  useEscapeKey(open, onClose);

  useEffect(() => {
    if (venueOptions.length > 0 && !venueOptions.includes(mVenue)) {
      setMVenue(venueOptions[0]);
    }
  }, [venueOptions, mVenue]);

  if (!open) return null;

  const toggle = (list: string[], code: string): string[] =>
    list.includes(code) ? list.filter((c) => c !== code) : [...list, code];

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const baseName = nameDe.trim() || nameEn.trim();
    if (!baseName) return;
    setSaving(true);
    try {
      await postJson('/api/v3/menu/items/extended', {
        venue_name: mVenue,
        category: mCat.trim(),
        name: baseName,
        price_minor: parseEurToMinor(mPrice),
        dining_mode: mDining,
        allergens: allergens.join(','),
        name_de: nameDe.trim() || baseName,
        name_en: nameEn.trim() || baseName,
        desc_de: descDe.trim(),
        desc_en: descEn.trim(),
        allergen_codes: allergens,
        additive_codes: additives,
        dietary_tags: dietary,
      });
      setNameDe('');
      setNameEn('');
      setDescDe('');
      setDescEn('');
      setAllergens([]);
      setAdditives([]);
      setDietary([]);
      onClose();
      onNotify(`Added menu item '${baseName}'`);
      await onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Add Dish or Beverage to POS Menu">
      <button type="button" className="modal-scrim" aria-label="Close dialog" onClick={onClose} tabIndex={-1} />
      <div className="modal-card" style={{ maxWidth: 560, maxHeight: '90vh', overflowY: 'auto' }}>
        <div className="card-head">
          <h3 className="card-title">Add Dish / Beverage (DE / EN · EU Allergens)</h3>
          <button type="button" className="btn btn-sm" onClick={onClose}>Close</button>
        </div>
        <form onSubmit={(e) => void handleSubmit(e)} className="card-pad" style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <div>
              <label className="field-label">Venue</label>
              <select className="select" aria-label="Menu item venue" value={mVenue} onChange={(e) => setMVenue(e.target.value)}>
                {venueOptions.map((vn) => <option key={vn} value={vn}>{vn}</option>)}
              </select>
            </div>
            <div>
              <label className="field-label">Category</label>
              <input className="input" aria-label="Menu item category" required value={mCat} onChange={(e) => setMCat(e.target.value)} />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <div>
              <label className="field-label">Name (Deutsch)</label>
              <input className="input" required aria-label="Dish or drink German name" placeholder="z. B. Zanderfilet auf Rieslingsauce" value={nameDe} onChange={(e) => setNameDe(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Name (English)</label>
              <input className="input" aria-label="Dish or drink English name" placeholder="e.g. Pike-perch fillet in Riesling sauce" value={nameEn} onChange={(e) => setNameEn(e.target.value)} />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <div>
              <label className="field-label">Beschreibung (DE, optional)</label>
              <input className="input" aria-label="German menu description" placeholder="mit Kräuterkartoffeln & Saisongemüse" value={descDe} onChange={(e) => setDescDe(e.target.value)} />
            </div>
            <div>
              <label className="field-label">Description (EN, optional)</label>
              <input className="input" aria-label="English menu description" placeholder="with herb potatoes & seasonal vegetables" value={descEn} onChange={(e) => setDescEn(e.target.value)} />
            </div>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 10 }}>
            <div>
              <label className="field-label">Gross Price (EUR)</label>
              <input className="input num" aria-label="Gross price EUR" required value={mPrice} onChange={(e) => setMPrice(e.target.value)} />
            </div>
            <div>
              <label className="field-label">German VAT Tier (§ 12 Abs. 2 Nr. 15 UStG)</label>
              <select className="select" aria-label="German VAT tier" value={mDining} onChange={(e) => setMDining(e.target.value as 'dine_in' | 'takeaway')}>
                <option value="takeaway">Food (7% MwSt: Dine-In &amp; Takeaway)</option>
                <option value="dine_in">Beverages / Standard (19% MwSt)</option>
              </select>
            </div>
          </div>

          <div>
            <div className="field-label">EU Allergene (A–N · LMIV 1169/2011)</div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
              {EU_ALLERGENS.map(([code, label]) => {
                const active = allergens.includes(code);
                return (
                  <button
                    key={code}
                    type="button"
                    aria-pressed={active}
                    title={`${code}: ${label}`}
                    className={`btn btn-sm ${active ? 'btn-primary' : ''}`}
                    style={{ padding: '2px 7px', fontSize: 11 }}
                    onClick={() => setAllergens((cur) => toggle(cur, code))}
                  >
                    <strong>{code}</strong> {label}
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <div className="field-label">Zusatzstoffe (1–15 · LMZDV)</div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
              {DE_ADDITIVES.map(([code, label]) => {
                const active = additives.includes(code);
                return (
                  <button
                    key={code}
                    type="button"
                    aria-pressed={active}
                    title={`${code}: ${label}`}
                    className={`btn btn-sm ${active ? 'btn-primary' : ''}`}
                    style={{ padding: '2px 7px', fontSize: 11 }}
                    onClick={() => setAdditives((cur) => toggle(cur, code))}
                  >
                    <strong>{code}</strong> {label}
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <div className="field-label">Ernährung / Dietary Tags</div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
              {DIETARY_TAGS.map((tag) => {
                const active = dietary.includes(tag);
                return (
                  <button
                    key={tag}
                    type="button"
                    aria-pressed={active}
                    className={`btn btn-sm ${active ? 'btn-primary' : ''}`}
                    onClick={() => setDietary((cur) => toggle(cur, tag))}
                  >
                    {tag.replace('_', ' ')}
                  </button>
                );
              })}
            </div>
          </div>

          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button type="button" className="btn" onClick={onClose}>Cancel</button>
            <button type="submit" className="btn btn-primary" disabled={saving}>
              {saving ? 'Saving…' : 'Save Menu Item'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
