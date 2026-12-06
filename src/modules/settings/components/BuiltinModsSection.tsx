import { PuzzlePieceIcon } from "@phosphor-icons/react";
import { type ReactNode } from "react";

import { SectionCard, SegmentedControl, Switch } from "@/components";
import { m } from "@/i18n";
import type { ForcibleMapSkin } from "@/lib/tauri";

import { useForcibleMapSkins } from "../api";
import { useLoadedSettings, useUpdateSettings } from "../api";
import {
  baseSkinsOptions,
  mapSkinDescription,
  mapSkinOptions,
  missingChoices,
} from "../builtinMods";
import { ChampionsSelect, useChampionOptions } from "./ChampionsSelect";
import { CharacterInkingRows, choiceDescription } from "./CharacterInkingRows";
import { ForcedMapSkinPicker } from "./ForcedMapSkinPicker";
import { MapDecorationsControl } from "./MapDecorationsControl";
import { SettingRow } from "./SettingRow";
import { SettingRows } from "./SettingRows";

/** The switches for the mods the manager generates, one row each. */
export function BuiltinModsSection() {
  const settings = useLoadedSettings();
  const update = useUpdateSettings();
  return (
    <SectionCard
      title={m.settings_tab_builtins_title()}
      icon={<PuzzlePieceIcon className="size-5" />}
      description={m.settings_builtins_description()}
    >
      <SettingRows>
        <SettingRow
          setting="builtinMods.defaultWardSkins"
          description={m.settings_builtins_ward_skins_description()}
          hint={m.settings_builtins_ward_skins_hint()}
          control={
            <Switch
              checked={settings.builtinMods.defaultWardSkins}
              onCheckedChange={(checked) =>
                update({ builtinMods: { ...settings.builtinMods, defaultWardSkins: checked } })
              }
            />
          }
        />

        <SettingRow
          setting="builtinMods.baseSkins"
          description={m.settings_builtins_base_skins_description()}
          hint={m.settings_builtins_base_skins_hint()}
          control={
            <SegmentedControl
              aria-label={m.settings_builtins_base_skins_title()}
              options={baseSkinsOptions()}
              value={settings.builtinMods.baseSkins ?? "off"}
              onChange={(baseSkins) =>
                update({ builtinMods: { ...settings.builtinMods, baseSkins } })
              }
            />
          }
        />

        <BaseSkinsChampionsRow />

        <SettingRow
          setting="builtinMods.mapSkin"
          description={mapSkinDescription(settings.builtinMods.mapSkin ?? "game")}
          hint={m.settings_builtins_map_skin_hint()}
          control={
            <SegmentedControl
              aria-label={m.settings_builtins_map_skin_title()}
              options={mapSkinOptions()}
              value={settings.builtinMods.mapSkin ?? "game"}
              onChange={(mapSkin) => update({ builtinMods: { ...settings.builtinMods, mapSkin } })}
            />
          }
        />

        <ForcedMapSkinRow />

        <SettingRow
          setting="builtinMods.mapDecorations"
          layout="stacked"
          description={m.settings_builtins_map_decorations_description()}
          hint={m.settings_builtins_map_decorations_hint()}
          control={<MapDecorationsControl />}
        />

        <CharacterInkingRows />
      </SettingRows>
    </SectionCard>
  );
}

/** The champions that base skins covers, drawn only while the scope is `chosenChampions`. */
function BaseSkinsChampionsRow() {
  const settings = useLoadedSettings();
  const update = useUpdateSettings();
  const hidden = settings.builtinMods.baseSkins !== "chosenChampions";
  const chosen = settings.builtinMods.baseSkinsChampions ?? [];
  const { leaguePath, options, isPending } = useChampionOptions(!hidden);

  const missing = isPending
    ? []
    : missingChoices(
        chosen,
        options.map((option) => option.value),
      );

  return (
    <SettingRow
      setting="builtinMods.baseSkinsChampions"
      dependent
      hidden={hidden}
      layout="stacked"
      description={choiceDescription({
        hasPath: !!leaguePath,
        noPath: m.settings_builtins_base_skins_champions_no_path(),
        empty: chosen.length === 0,
        emptyText: m.settings_builtins_base_skins_champions_empty(),
        missing,
        fallback: m.settings_builtins_base_skins_champions_description(),
      })}
      control={
        <ChampionsSelect
          options={options}
          selected={chosen}
          placeholder={m.settings_builtins_base_skins_champions_placeholder()}
          label={m.settings_builtins_base_skins_champions_title()}
          disabled={!leaguePath || isPending}
          onChange={(baseSkinsChampions) =>
            update({ builtinMods: { ...settings.builtinMods, baseSkinsChampions } })
          }
        />
      }
    />
  );
}

/** The chosen skin's row, drawn only while the map skin mode is `forced`. */
function ForcedMapSkinRow() {
  const settings = useLoadedSettings();
  const update = useUpdateSettings();
  const { data: skins = [], isPending } = useForcibleMapSkins(settings.leaguePath);
  const hasPath = !!settings.leaguePath;
  const value = settings.builtinMods.forcedMapSkin ?? "";

  return (
    <SettingRow
      setting="builtinMods.forcedMapSkin"
      dependent
      hidden={settings.builtinMods.mapSkin !== "forced"}
      description={forcedMapSkinDescription(value, skins, hasPath, isPending)}
      hint={m.settings_builtins_forced_map_skin_hint()}
      control={
        <ForcedMapSkinPicker
          skins={skins}
          value={value}
          disabled={!hasPath || isPending}
          onChange={(forcedMapSkin) =>
            update({ builtinMods: { ...settings.builtinMods, forcedMapSkin } })
          }
        />
      }
    />
  );
}

/** What the chosen skin row says about the choice as it stands. */
function forcedMapSkinDescription(
  value: string,
  skins: ForcibleMapSkin[],
  hasPath: boolean,
  isPending: boolean,
): ReactNode {
  if (!hasPath) {
    return m.settings_builtins_forced_map_skin_no_path_description();
  }

  if (value === "") {
    return m.settings_builtins_forced_map_skin_none_description();
  }

  if (!isPending && !skins.some((skin) => skin.name === value)) {
    return (
      <span className="text-warning-text">
        {m.settings_builtins_forced_map_skin_missing_description({ name: value })}
      </span>
    );
  }

  return m.settings_builtins_forced_map_skin_description();
}
