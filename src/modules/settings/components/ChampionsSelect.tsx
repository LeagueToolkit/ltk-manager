import { useQuery } from "@tanstack/react-query";

import { Button, Inline, MultiSelect, type MultiSelectOption, Stack } from "@/components";
import { m } from "@/i18n";
import { championQueries } from "@/modules/champions";

import { useLoadedSettings } from "../api";

/**
 * Reads the champions of the League install as options keyed by lowercased id. Reads nothing
 * while `enabled` is `false` or no League path is set.
 */
export function useChampionOptions(enabled: boolean) {
  const leaguePath = useLoadedSettings().leaguePath;
  const { data, isPending } = useQuery({
    ...championQueries.roster(leaguePath),
    enabled: enabled && !!leaguePath,
  });

  const options: MultiSelectOption[] = (data ?? []).map((champion) => ({
    value: champion.id.toLowerCase(),
    label: champion.name ?? champion.id,
  }));
  return { leaguePath, options, isPending };
}

interface ChampionsSelectProps {
  options: MultiSelectOption[];
  selected: readonly string[];
  label: string;
  placeholder: string;
  disabled: boolean;
  onChange: (selected: string[]) => void;
}

/**
 * The champion list of a built-in mod, with actions that select every listed champion or clear
 * the list. `onChange` receives the champion names in sorted order.
 */
export function ChampionsSelect({
  options,
  selected,
  label,
  placeholder,
  disabled,
  onChange,
}: ChampionsSelectProps) {
  const selectAll = () => onChange(options.map((option) => option.value).sort());

  return (
    <Stack gap={2}>
      <MultiSelect
        variant="field"
        options={options}
        selected={new Set(selected)}
        placeholder={placeholder}
        label={label}
        disabled={disabled}
        onChange={(next) => onChange([...next].sort())}
      />

      <Inline gap={2}>
        <Button
          size="sm"
          variant="ghost"
          disabled={disabled || options.length === 0}
          onClick={selectAll}
        >
          {m.settings_builtins_champions_select_all_action()}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={disabled || selected.length === 0}
          onClick={() => onChange([])}
        >
          {m.settings_builtins_champions_clear_action()}
        </Button>
      </Inline>
    </Stack>
  );
}
