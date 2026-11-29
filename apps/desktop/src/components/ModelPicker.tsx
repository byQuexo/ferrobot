import type { JSX } from "preact";
import { useEffect, useState } from "preact/hooks";

import type { ModelInfo, ProviderKind, ThinkingLevel } from "../api.ts";
import { useApp } from "../context.ts";
import { modelOptions } from "../lib/models.ts";
import { Choice } from "./ui.tsx";

const LEVELS: [ThinkingLevel, string][] = [
  ["low", "Low"],
  ["medium", "Medium"],
  ["high", "High"],
  ["xhigh", "Extra high"],
  ["max", "Max"],
];

/** How hard a model thinks; empty is the provider's default. */
export function ThinkingPicker(props: {
  value: ThinkingLevel | null;
  onChange: (v: ThinkingLevel | null) => void;
}): JSX.Element {
  return (
    <select
      value={props.value ?? ""}
      onChange={(e) => {
        const v = e.currentTarget.value;
        props.onChange(v === "" ? null : (v as ThinkingLevel));
      }}
    >
      <option value="">The provider’s default</option>
      {LEVELS.map(([v, label]) => (
        <option key={v} value={v}>
          {label}
        </option>
      ))}
    </select>
  );
}

/** A model field: the provider's models (or the kind's suggestions before it exists) to pick from, or any id typed in. */
export function ModelPicker(props: {
  provider?: string;
  kind: ProviderKind;
  value: string;
  placeholder: string;
  onChange: (v: string) => void;
  /** Reports a typed model on blur or Enter only, where each change is saved. */
  lazy?: boolean;
}): JSX.Element {
  const { client } = useApp();
  const [models, setModels] = useState<ModelInfo[]>([]);
  const source = props.provider ?? props.kind;
  useEffect(() => {
    let live = true;
    setModels([]);
    const list = props.provider
      ? client.providerModels(props.provider)
      : client.kindModels(props.kind);
    list.then(
      (l) => {
        if (live) setModels(l.models);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [source]);
  return (
    <Choice
      key={source}
      value={props.value}
      options={modelOptions(models, props.value)}
      placeholder={props.placeholder}
      lazy={props.lazy}
      onChange={props.onChange}
    />
  );
}
