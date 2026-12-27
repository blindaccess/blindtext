# Put a finished package in the place of the one before, or leave that one as it was.
# STAGING is a folder of OUTPUT with the unpacked files and their archive, both called NAME.
publish_package() { # STAGING NAME OUTPUT
  # A move to a folder would leave the archive inside it.
  if [ -d "$3/$2.tar.gz" ]; then
    echo "error: $3/$2.tar.gz es una carpeta; no se publicó el paquete" >&2
    return 1
  fi
  if [ -e "$3/$2" ]; then
    mv -- "$3/$2" "$1/previous" || {
      echo "error: no se pudo publicar el paquete; quedó el anterior" >&2
      return 1
    }
  fi
  if mv -- "$1/$2" "$3/$2"; then
    # The new archive takes the name of the old one in a single step.
    if mv -f -- "$1/$2.tar.gz" "$3/$2.tar.gz"; then
      rm -rf -- "$1/previous"
      return 0
    fi
    mv -- "$3/$2" "$1/$2"
  fi
  # What could not be taken away again is not mixed with the package from before.
  if [ -e "$3/$2" ]; then
    echo "error: no se pudo publicar el paquete; el nuevo quedó sin su archivo" >&2
  elif [ ! -e "$1/previous" ] || mv -- "$1/previous" "$3/$2"; then
    echo "error: no se pudo publicar el paquete; quedó el anterior" >&2
  else
    echo "error: no se pudo publicar el paquete" >&2
  fi
  return 1
}

# Remove what was prepared, unless it has the only copy of the package that was there.
discard_staging() { # STAGING
  if [ -e "$1/previous" ]; then
    echo "error: el paquete anterior quedó en $1/previous" >&2
  else
    rm -rf -- "$1"
  fi
}
