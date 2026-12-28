# shellcheck shell=bash
# common output of blindtext's scripts, designed for a screen reader. It is loaded with `source`; it
# is not run on its own. Compatible with bash 3.2 and Linux.
#
# output rules:
# - first the result of each step, then the detail if it failed.
# - one line per step: "paso 2 de 5: clippy", then "listo: clippy" or "error: clippy falló. ...".
# - final line: "resultado: 5 de 5 pasos pasaron" or "resultado: 1 falló: clippy".
# - no color, no progress bars, no drawings.
# - without --detalle, each tool's output goes to a file and only the last 30 lines of what failed
#   are shown.
# - with --json, stdout carries only a JSON object with the steps and the result.

OUTPUT_DETAIL=0
OUTPUT_JSON=0
OUTPUT_TOTAL=0
OUTPUT_NUMBER=0
OUTPUT_FOLDER=""
OUTPUT_NAMES=()
OUTPUT_STATES=()
OUTPUT_FILES=()
OUTPUT_MESSAGES=()
OUTPUT_NOTIFICATIONS=()

# reads the common options. $1 is the script's usage, the rest are its arguments. There is never
# color, so NO_COLOR is always satisfied and is exported to the tools.
output_start() {
  local usage_text="$1"
  shift
  export CARGO_TERM_COLOR=never
  export CARGO_TERM_PROGRESS_WHEN=never
  export NO_COLOR=1
  local argument
  for argument in "$@"; do
    case "$argument" in
      --detalle) OUTPUT_DETAIL=1 ;;
      --json) OUTPUT_JSON=1 ;;
      --ayuda | -h)
        printf '%s\n' "$usage_text"
        exit 0
        ;;
      *)
        echo "error: opción desconocida '$argument'. usá --ayuda para ver las opciones" >&2
        exit 2
        ;;
    esac
  done
  if [ "$OUTPUT_DETAIL" -eq 0 ]; then
    local base="${TMPDIR:-/tmp}"
    OUTPUT_FOLDER=$(mktemp -d "${base%/}/blindtext.XXXXXX") || {
      echo "error: no se pudo crear la carpeta temporal. revisá el espacio y los permisos de ${TMPDIR:-/tmp}" >&2
      exit 2
    }
  fi
}

# sets how many steps there will be and says where the tools' output goes.
output_begin() {
  OUTPUT_TOTAL="$1"
  if [ "$OUTPUT_JSON" -eq 0 ] && [ -n "$OUTPUT_FOLDER" ]; then
    echo "salida de cada herramienta en: $OUTPUT_FOLDER"
  fi
}

# writes a line of text for the person, except in json mode.
output_line() {
  if [ "$OUTPUT_JSON" -eq 0 ]; then
    printf '%s\n' "$1"
  fi
}

# warnings that do not make the script fail.
output_notice() {
  OUTPUT_NOTIFICATIONS+=("$1")
  output_line "aviso: $1"
}

# announces the next step: "paso 2 de 5: clippy"
output_start_step() {
  OUTPUT_NUMBER=$((OUTPUT_NUMBER + 1))
  output_line "paso $OUTPUT_NUMBER de $OUTPUT_TOTAL: $1"
}

# closes a step. $1 name, $2 status (ok, fallo or salteada), $3 help message, $4 output file
output_end_step() {
  local object_name="$1" current_status="$2" correspondence="$3" file_item="${4:-}"
  OUTPUT_NAMES+=("$object_name")
  OUTPUT_STATES+=("$current_status")
  OUTPUT_MESSAGES+=("$correspondence")
  OUTPUT_FILES+=("$file_item")
  case "$current_status" in
    ok) output_line "listo: $object_name" ;;
    salteada) output_line "salteada: $correspondence" ;;
    *)
      output_line "error: $correspondence"
      if [ -n "$file_item" ] && [ "$OUTPUT_JSON" -eq 0 ]; then
        echo "detalle completo en: $file_item"
        echo "últimas 30 líneas de la salida:"
        tail -n 30 "$file_item"
      fi
      ;;
  esac
}

# runs a step. $1 name, $2 what to do if it fails, the rest is the command or function.
output_step() {
  local object_name="$1" tracking_path="$2" current_status file_item=""
  shift 2
  output_start_step "$object_name"
  if [ "$OUTPUT_DETAIL" -eq 1 ]; then
    if [ "$OUTPUT_JSON" -eq 1 ]; then
      "$@" >&2
      current_status=$?
    else
      "$@"
      current_status=$?
    fi
  else
    file_item="$OUTPUT_FOLDER/paso-$OUTPUT_NUMBER-${object_name// /-}.txt"
    "$@" >"$file_item" 2>&1
    current_status=$?
  fi
  if [ "$current_status" -eq 0 ]; then
    output_end_step "$object_name" ok "" "$file_item"
  elif [ "$current_status" -eq 2 ]; then
    output_end_step "$object_name" salteada "$object_name no se pudo verificar. $tracking_path" "$file_item"
  else
    output_end_step "$object_name" fallo "$object_name falló. $tracking_path" "$file_item"
  fi
}

# step that cannot run because a tool is missing. $1 name, $2 what to do.
output_step_missing() {
  output_start_step "$1"
  output_end_step "$1" salteada "$1 no se puede correr. $2" ""
}

# text safe inside JSON quotes.
output_json_text() {
  local spoken_text="$1" code octal character escaped
  spoken_text=${spoken_text//\\/\\\\}
  spoken_text=${spoken_text//\"/\\\"}
  # The control characters are not allowed as they are.
  if [[ "$spoken_text" == *[[:cntrl:]]* ]]; then
    for ((code = 1; code < 32; code++)); do
      printf -v octal '%03o' "$code"
      # shellcheck disable=SC2059 # the format is the octal escape itself
      printf -v character "\\$octal"
      printf -v escaped '\\u%04x' "$code"
      spoken_text=${spoken_text//"$character"/"$escaped"}
    done
  fi
  printf '"%s"' "$spoken_text"
}

# Resolves the final status; a missing resource does not become approval.
output_final() {
  local item_index=0 quantity=${#OUTPUT_NAMES[@]} failures=0 bypassed_items=0 listing=""
  while [ "$item_index" -lt "$quantity" ]; do
    case "${OUTPUT_STATES[$item_index]}" in
      fallo)
        failures=$((failures + 1))
        listing="$listing${listing:+, }${OUTPUT_NAMES[$item_index]}"
        ;;
      salteada) bypassed_items=$((bypassed_items + 1)) ;;
    esac
    item_index=$((item_index + 1))
  done
  if [ "$OUTPUT_JSON" -eq 1 ]; then
    output_json "$quantity" "$failures" "$bypassed_items"
  else
    output_summary_text "$quantity" "$failures" "$bypassed_items" "$listing"
  fi
  if [ "$failures" -gt 0 ]; then
    return 1
  fi
  if [ "$bypassed_items" -gt 0 ]; then
    return 2
  fi
  return 0
}

output_summary_text() {
  local quantity="$1" failures="$2" bypassed_items="$3" listing="$4"
  if [ "$failures" -eq 0 ] && [ "$bypassed_items" -eq 0 ]; then
    echo "resultado: $quantity de $quantity pasos pasaron"
  elif [ "$failures" -gt 0 ]; then
    echo "resultado: $failures fallaron: $listing"
  else
    echo "resultado: $bypassed_items compuertas salteadas"
  fi
  echo "verificar: $((quantity - failures - bypassed_items)) aprobadas, $failures fallidas, $bypassed_items salteadas"
}

# Keeps the previous fields and adds counts of failures and skipped steps.
output_json() {
  local quantity="$1" failures="$2" bypassed_items="$3" outcome=ok
  if [ "$bypassed_items" -gt 0 ]; then
    outcome=salteada
  fi
  if [ "$failures" -gt 0 ]; then
    outcome=fallo
  fi
  printf '{"resultado":%s,"pasaron":%d,"total":%d,"fallidas":%d,"salteadas":%d,"avisos":[' \
    "$(output_json_text "$outcome")" "$((quantity - failures - bypassed_items))" "$quantity" "$failures" "$bypassed_items"
  output_json_notifications
  printf '],"pasos":['
  output_json_steps "$quantity"
  printf ']}\n'
}

output_json_notifications() {
  local item_index=0 comma=""
  while [ "$item_index" -lt "${#OUTPUT_NOTIFICATIONS[@]}" ]; do
    printf '%s%s' "$comma" "$(output_json_text "${OUTPUT_NOTIFICATIONS[$item_index]}")"
    comma=","
    item_index=$((item_index + 1))
  done
}

output_json_steps() {
  local quantity="$1" item_index=0 comma=""
  while [ "$item_index" -lt "$quantity" ]; do
    printf '%s{"numero":%d,"nombre":%s,"estado":%s,"mensaje":%s,"archivo":%s}' \
      "$comma" "$((item_index + 1))" \
      "$(output_json_text "${OUTPUT_NAMES[$item_index]}")" \
      "$(output_json_text "${OUTPUT_STATES[$item_index]}")" \
      "$(output_json_text "${OUTPUT_MESSAGES[$item_index]}")" \
      "$(output_json_text "${OUTPUT_FILES[$item_index]}")"
    comma=","
    item_index=$((item_index + 1))
  done
}
