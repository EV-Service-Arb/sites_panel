import { Button, ConfirmDialog, DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger, Input, Select, SelectContent, SelectItem, SelectTrigger, SelectValue, Switch, toast } from "@evinvest/uikit";
import { ArrowLeft, MapPin, Plus, X } from "lucide-react";
import { type ReactNode, useEffect, useId, useState } from "react";

import type { Calendar } from "@/entities/calendar";
import { brandsOf, usePlaces } from "@/entities/place";
import { api } from "@/shared/api";
import type { Currency } from "@/shared/api/schema";
import { useT } from "@/shared/i18n";
import { openView } from "@/shared/lib/router";
import { currencyOf } from "@/shared/config/money";
import { CurrencyField, SaidCurrencyField } from "@/shared/ui/currency-field";
import { notifyFailure } from "@/shared/ui/notify";
import { ScreenFrame } from "@/shared/ui/screen-frame";

import { type CalendarDraft, EMPTY_DRAFT, bodyOf, draftOf, routingCurrencyOf } from "../model/draft";
import { WorkersCard } from "./workers-card";

const ZONES = Intl.supportedValuesOf("timeZone");

/** A calendar's settings (Figma 18d): its places and slot rules saved as each field is left, its workers beside them. */
export function CalendarSettings({ calendar, calendars, jobs, onClose }: { calendar: Calendar; calendars: Calendar[]; jobs: ReadonlyMap<number, number>; onClose: () => void }) {
  const t = useT();
  const [deleting, setDeleting] = useState(false);
  // The versions this screen's own saves made: the fields start over only for someone else's.
  const [ours, setOurs] = useState([calendar.updated_at]);
  const own = ours.includes(calendar.updated_at);
  const save = async (d: CalendarDraft) => {
    const body = bodyOf(d);
    if (body === null) return;
    const expected = own ? ours.at(-1) : calendar.updated_at;
    if (expected === undefined) throw new Error("ours starts with the calendar's version");
    const { data, error } = await api().PUT("/calendars/{id}", { params: { path: { id: calendar.id } }, body: { ...body, expected_updated_at: expected } });
    if (error) return notifyFailure(error, t);
    setOurs((o) => [...o, data.updated_at]);
  };
  return (
    <ScreenFrame
      title={t("cal.settings.title", { name: calendar.name })}
      description={t("cal.settings.saved")}
      actions={
        <Button variant="outline" onClick={onClose}>
          <ArrowLeft aria-hidden />
          {t("cal.backToCalendar")}
        </Button>
      }
    >
      <div className="grid gap-4 xl:grid-cols-(--grid-calendar-settings) xl:items-start">
        <div className="flex flex-col gap-4 rounded-lg border border-border p-4">
          <CalendarFields key={own ? "own" : calendar.updated_at} initial={draftOf(calendar)} calendars={calendars.filter((c) => c.id !== calendar.id)} onCommit={(d) => void save(d)} />
          <ConfirmDialog
            open={deleting}
            onOpenChange={setDeleting}
            trigger={
              <Button variant="ghost" className="self-start text-accent-error">
                {t("cal.delete")}
              </Button>
            }
            title={t("cal.delete.title", { name: calendar.name })}
            description={t("cal.delete.body")}
            tone="error"
            confirmLabel={t("cal.delete")}
            onConfirm={async () => {
              const { error } = await api().DELETE("/calendars/{id}", { params: { path: { id: calendar.id } }, body: { expected_updated_at: calendar.updated_at } });
              if (error) throw new Error(error.error);
              openView({ view: "calendar", params: {} }, { replace: true });
            }}
          />
        </div>
        <WorkersCard calendar={calendar} jobs={jobs} />
      </div>
    </ScreenFrame>
  );
}

/** A new calendar: every field said, then created at once. */
export function NewCalendar({ calendars, onClose }: { calendars: Calendar[]; onClose: (id: number | null) => void }) {
  const t = useT();
  const [draft, setDraft] = useState<CalendarDraft>(EMPTY_DRAFT);
  const [busy, setBusy] = useState(false);
  const [pricing, setPricing] = useState<{ brand: string; currency: Currency | null } | null>(null);
  useEffect(() => {
    if (draft.brand === "") return;
    let current = true;
    void api()
      .GET("/pricing/{brand}", { params: { path: { brand: draft.brand } } })
      .then(({ data, error }) => {
        if (!current) return;
        if (error) return notifyFailure(error, t);
        setPricing({ brand: data.brand_id, currency: data.model === null ? null : currencyOf(data.model.currency) });
      });
    return () => {
      current = false;
    };
  }, [draft.brand, t]);
  // undefined while the brand's pricing is not read yet
  const brandCurrency = pricing !== null && pricing.brand === draft.brand ? pricing.currency : undefined;
  const body = brandCurrency === undefined ? null : bodyOf({ ...draft, routingCurrency: routingCurrencyOf(brandCurrency, draft.deposit) ?? draft.routingCurrency });
  const create = async () => {
    if (body === null) return;
    setBusy(true);
    const { data, error } = await api().POST("/calendars", { body: { ...body, brand: draft.brand } });
    setBusy(false);
    if (error) return notifyFailure(error, t);
    toast.positive(t("cal.created"));
    onClose(data.id);
  };
  return (
    <ScreenFrame
      title={t("cal.new")}
      actions={
        <Button variant="outline" onClick={() => onClose(null)}>
          <ArrowLeft aria-hidden />
          {t("cal.backToCalendar")}
        </Button>
      }
    >
      <div className="flex max-w-xl flex-col gap-4 rounded-lg border border-border p-4">
        <CalendarFields initial={draft} calendars={calendars} onCommit={setDraft} brandOpen brandCurrency={brandCurrency} />
        <Button className="self-start" disabled={busy || body === null || draft.brand === "" || draft.name.trim() === "" || draft.time_zone === ""} onClick={() => void create()}>
          {t("cal.create")}
        </Button>
      </div>
    </ScreenFrame>
  );
}

/** The calendar's own fields; `onCommit` hears each one as it is left (a text) or set (a choice). */
function CalendarFields({
  initial,
  calendars,
  onCommit,
  brandOpen = false,
  brandCurrency,
}: {
  initial: CalendarDraft;
  calendars: Calendar[];
  onCommit: (d: CalendarDraft) => void;
  brandOpen?: boolean;
  /** A new calendar's brand's pricing currency: null for none, undefined while unread. */
  brandCurrency?: Currency | null | undefined;
}) {
  const t = useT();
  const id = useId();
  const places = usePlaces();
  const [d, setD] = useState(initial);
  const type = (patch: Partial<CalendarDraft>) => setD((x) => ({ ...x, ...patch }));
  const commit = (patch: Partial<CalendarDraft> = {}) => {
    const next = { ...d, ...patch };
    setD(next);
    onCommit(next);
  };
  const taken = new Map(calendars.filter((c) => c.brand === d.brand).flatMap((c) => c.places.map((p) => [p, c.name] as const)));
  const addable = places.filter((p) => p.brand === d.brand && p.location !== null && !d.places.includes(p.location));
  const number = (key: "duration" | "step" | "buffer" | "notice" | "horizon" | "explore" | "window" | "maturity" | "prior", unit: string) => (
    <span className="flex items-center gap-1.5">
      <Input id={`${id}-${key}`} className="w-20 text-right tabular-nums" inputMode="numeric" value={d[key]} onChange={(e) => type({ [key]: e.target.value })} onBlur={() => commit()} />
      <span className="w-8 text-sm text-ink-soft">{unit}</span>
    </span>
  );

  // the brand's pricing, else what the calendar routes in; undefined while a new calendar's brand is unread
  const depositSaid = brandOpen && brandCurrency === undefined ? undefined : (brandCurrency ?? d.routingCurrency);

  return (
    <div className="flex flex-col gap-4">
      {brandOpen ? (
        <Row label={t("cal.field.brand")} htmlFor={`${id}-brand`}>
          <Select value={d.brand} onValueChange={(brand) => commit({ brand, places: [] })}>
            <SelectTrigger id={`${id}-brand`} className="w-48">
              <SelectValue placeholder={t("cal.field.brand.pick")} />
            </SelectTrigger>
            <SelectContent>
              {brandsOf(places, undefined).map((b) => (
                <SelectItem key={b} value={b}>
                  {b}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Row>
      ) : (
        <p className="font-mono text-xs uppercase tracking-wide text-ink-soft">{d.brand}</p>
      )}
      <Row label={t("cal.field.name")} htmlFor={`${id}-name`}>
        <Input id={`${id}-name`} className="w-60" value={d.name} placeholder={t("cal.field.name.example")} onChange={(e) => type({ name: e.target.value })} onBlur={() => commit()} />
      </Row>
      <div className="flex flex-col gap-2">
        <span className="text-sm text-ink">{t("cal.field.places")}</span>
        <div className="flex flex-wrap gap-2">
          {d.places.map((p) => (
            <span key={p} className="flex items-center gap-1 rounded-md border border-border px-2 py-1 text-sm">
              <MapPin aria-hidden className="size-3.5 text-ink-soft" />
              {p}
              <button type="button" aria-label={t("cal.field.places.remove", { place: p })} onClick={() => commit({ places: d.places.filter((x) => x !== p) })}>
                <X aria-hidden className="size-3.5" />
              </button>
            </span>
          ))}
          {d.brand !== "" && addable.length > 0 && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="outline" size="sm">
                  <Plus aria-hidden />
                  {t("cal.field.places.add")}
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent>
                {addable.map((p) => {
                  const location = p.location ?? "";
                  const other = taken.get(location);
                  return (
                    <DropdownMenuItem key={location} disabled={other !== undefined} onSelect={() => commit({ places: [...d.places, location] })}>
                      {location}
                      {other !== undefined && <span className="text-xs text-ink-soft">{t("cal.field.places.in", { name: other })}</span>}
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
        <p className="text-xs text-ink-soft">{t("cal.field.places.hint")}</p>
      </div>
      <Row label={t("cal.field.tz")} htmlFor={`${id}-tz`}>
        <Input id={`${id}-tz`} className="w-48 font-mono" list={`${id}-zones`} value={d.time_zone} placeholder="Europe/Paris" onChange={(e) => type({ time_zone: e.target.value })} onBlur={() => commit()} />
        <datalist id={`${id}-zones`}>
          {ZONES.map((z) => (
            <option key={z} value={z} />
          ))}
        </datalist>
      </Row>
      <Row label={t("cal.field.duration")} htmlFor={`${id}-duration`}>
        {number("duration", t("cal.unit.min"))}
      </Row>
      <Row label={t("cal.field.step")} hint={t("cal.field.step.hint")} htmlFor={`${id}-step`}>
        {number("step", t("cal.unit.min"))}
      </Row>
      <Row label={t("cal.field.buffer")} hint={t("cal.field.buffer.hint")} htmlFor={`${id}-buffer`}>
        {number("buffer", t("cal.unit.min"))}
      </Row>
      <Row label={t("cal.field.notice")} hint={t("cal.field.notice.hint")} htmlFor={`${id}-notice`}>
        {number("notice", t("cal.unit.min"))}
      </Row>
      <Row label={t("cal.field.horizon")} htmlFor={`${id}-horizon`}>
        {number("horizon", t("cal.unit.days"))}
      </Row>
      <Row label={t("cal.field.deposit")} hint={t("cal.field.deposit.hint")} htmlFor={`${id}-deposit`}>
        <span className="flex items-center gap-2">
          <Switch id={`${id}-deposit`} checked={d.deposit !== null} onCheckedChange={(on) => commit({ deposit: on ? { amount: "", currency: depositSaid ?? null } : null })} />
          {d.deposit !== null && (
            <>
              <Input className="w-20 text-right tabular-nums" inputMode="decimal" aria-label={t("cal.field.deposit.amount")} value={d.deposit.amount} onChange={(e) => d.deposit && type({ deposit: { ...d.deposit, amount: e.target.value } })} onBlur={() => commit()} />
              <SaidCurrencyField
                label={t("cal.field.deposit.currency")}
                said={depositSaid === undefined || depositSaid === d.deposit.currency ? depositSaid : null}
                value={d.deposit.currency}
                onChange={(currency) => d.deposit && commit({ deposit: { ...d.deposit, currency } })}
                className="w-24"
              />
            </>
          )}
        </span>
      </Row>
      <span className="text-sm text-ink">{t("cal.field.routing")}</span>
      <Row label={t("cal.field.explore")} hint={t("cal.field.explore.hint")} htmlFor={`${id}-explore`}>
        {number("explore", "%")}
      </Row>
      <Row label={t("cal.field.window")} hint={t("cal.field.window.hint")} htmlFor={`${id}-window`}>
        {number("window", t("cal.unit.days"))}
      </Row>
      <Row label={t("cal.field.maturity")} hint={t("cal.field.maturity.hint")} htmlFor={`${id}-maturity`}>
        {number("maturity", t("cal.unit.days"))}
      </Row>
      <Row label={t("cal.field.prior")} hint={t("cal.field.prior.hint")} htmlFor={`${id}-prior`}>
        {number("prior", "")}
      </Row>
      {(() => {
        const derived = brandOpen && brandCurrency !== undefined ? routingCurrencyOf(brandCurrency, d.deposit) : null;
        const hint = derived !== null ? t(brandCurrency === null ? "cal.field.routingCurrency.fromDeposit" : "cal.field.routingCurrency.fromPricing") : brandOpen ? t("cal.field.routingCurrency.required") : t("cal.field.routingCurrency.hint");
        return (
          <Row label={t("cal.field.routingCurrency")} hint={hint} htmlFor={`${id}-routing-currency`}>
            {brandOpen && brandCurrency === undefined ? (
              <span className="text-sm text-ink-soft">—</span>
            ) : derived !== null ? (
              <span id={`${id}-routing-currency`} className="font-mono text-sm text-ink">
                {derived}
              </span>
            ) : (
              <CurrencyField label={t("cal.field.routingCurrency")} value={d.routingCurrency} onChange={(routingCurrency) => commit({ routingCurrency })} className="w-24" />
            )}
          </Row>
        );
      })()}
    </div>
  );
}

function Row({ label, hint, htmlFor, children }: { label: string; hint?: string; htmlFor: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <label htmlFor={htmlFor} className="flex flex-col text-sm text-ink">
        {label}
        {hint && <span className="text-xs text-ink-soft">{hint}</span>}
      </label>
      {children}
    </div>
  );
}
