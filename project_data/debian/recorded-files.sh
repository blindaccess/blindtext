# shellcheck shell=sh
# A record of the files that an installation leaves, one in each line after its sum. A file that is not in it,
# or that is not as it says, is of the user: it is neither replaced nor removed.

# Tell whether a text is one of these lines. No program does it, so it cannot fail and look like a no.
is_line_of() { # TEXT LINES
  case "
$2
" in *"
$1
"*) return 0 ;; esac
  return 1
}

# Print the line of a file with these contents.
record_line() { # CONTENTS FILE
  recorded_sum=$(sha256sum <"$1") && printf '%s  %s\n' "${recorded_sum%% *}" "$2"
}

# Tell whether a file is as an installation left it: 1 says that it is not, and 2 that nobody can know.
is_recorded() { # RECORD FILE
  [ -e "$1" ] || return 1
  [ -r "$1" ] || return 2
  # a pipe in the place of a file would hold whoever reads it
  if [ -L "$2" ] || [ ! -f "$2" ]; then return 1; fi
  recorded_line=$(record_line "$2" "$2" 2>/dev/null) || return 2
  grep -qxF -- "$recorded_line" "$1"
}

# Give a file its place in one step, because a program may have the one before open. It is noted first, so
# that an installation that is cut knows it. One of the user stays.
offer_file() { # RECORD MODE SOURCE DESTINATION
  if [ -e "$4" ] || [ -L "$4" ]; then
    is_recorded "$1" "$4"
    case $? in 0) ;; 1) return 0 ;; *) return 1 ;; esac
  fi
  recorded_line=$(record_line "$3" "$4") || return 1
  printf '%s\n' "$recorded_line" >>"$1" || return 1
  [ -z "${recorded_new:-}" ] || printf '%s\n' "$recorded_line" >>"$recorded_new" || return 1
  recorded_copy=$(mktemp "$4.XXXXXX") || return 1
  if ! install -m "$2" -- "$3" "$recorded_copy" || ! mv -fT -- "$recorded_copy" "$4"; then
    rm -f -- "$recorded_copy"
    return 1
  fi
}

# Keep a copy of a file that is going to be replaced and that no installation left as it is. The path of its copy is
# in recorded_aside, which is empty if there was nothing to keep.
keep_changed() { # RECORD FILE
  recorded_aside=
  [ -e "$2" ] || [ -L "$2" ] || return 0
  is_recorded "$1" "$2"
  case $? in 0) return 0 ;; 1) ;; *) return 1 ;; esac
  recorded_aside=$(mktemp "$2.propio.XXXXXX") && cp -P -p --remove-destination -- "$2" "$recorded_aside"
}

# Remove what is as it was left, except what is also in KEPT. A file that cannot be known or removed fails, and
# then the record has to stay to try again. Without knowing what is kept nothing is removed.
remove_recorded() { # RECORD [KEPT]
  [ -e "$1" ] || return 0
  recorded_lines=$(cat -- "$1") || return 1
  recorded_kept=
  [ -z "${2:-}" ] || recorded_kept=$(cut -d ' ' -f 3- <"$2") || return 1
  recorded_status=0
  while read -r _ recorded_file; do
    # an old record may have a path without its beginning, which is another file in each folder
    case $recorded_file in
      /*) ;;
      *) echo "No sé de qué carpeta es $recorded_file, así que lo dejo."; continue ;;
    esac
    ! is_line_of "$recorded_file" "$recorded_kept" || continue
    is_recorded "$1" "$recorded_file"
    case $? in
      0) rm -f -- "$recorded_file" || recorded_status=1 ;;
      1) ;;
      *) recorded_status=1 ;;
    esac
  done <<LINES
$recorded_lines
LINES
  return "$recorded_status"
}

# The sums of the programs, services and starts of GNOME of the packages that came before the record. An
# unknown one is of the user: it stays when the reader goes away, and has a copy when it is replaced.
older_program="081427368a5eeb768af42761c9f4a818ebba05895af144dbc53deeb04339dfb2
196a8ea050df4ee68ef45f5efda4c1fd0fe6a047ea9f2f5806038963f4dfa8bd
1c54edd538fa6192401106246da0359f72500a8d08279a83b5a00f1216ca7959
1cbdfd97f8f267d03f8d27a29b5f56fd23cec34f00e2bc458ed9bf456b26af9e
94eb9dcb156aeb1f8acaba395bc8b79d70e1031fa328ffc255f213443421eabf
b70c121aae9c63c090a9521d8a62c39881fa8c3d2d4ce189ce8addbfafe9f6a8
bfeca48623b84dee77bc27d083d7fb5f99067e29a0e7163f5f5fe5c0ed765b39
46a55f58ac5c5899f5c62b423cec22cbbe523fcfa65b9f529dc40cb3910cd787
a57a5992b985581bac3ef3cf366f351032ab87ff57d68d05485ab4a76cef5c20
a37be83c2809f9f97e134ddb71ca65a7fb4b16f054ae9cf703f24a3504b0c644
70e9f3f4691f385878d84c9b32afb4e24d085503369397aa65d108a1d9433328
efc5f43fb90ee8a9aad4032a19fb0905fbaba2be1f6a8abc70c9b58f8084dde4
9d2e1dee62b13205baaf4db57e8a197aed653d706f302dab793051396e122871
db34339ec66456b2cfd9620e0148068f23e9dcb9679fbeaf0612fcbea9cdf183
3125d33185daf466cd339d9db50e2320fa0eae57664e5d8932de59018a18c0ac
4905114035c980a90dbc27fee87df7764dbffd5e581f151849eda3d750c940ff
04c3e59ded40571187d05e43258da5d7e6c9ae034bf72728cc49191c4db0bd20
645109c8b1404c8c33eb92a9f60420cd7745488a78aac30fd53b8f1c443f8165
42df6af44a69de75720fbd5e790cade205e0214046987361b1ef6b871e17d9a9
8dba763639daf534c783ee6a0dec74b08305c73a5b257c7c565fe77a4ddcbb11
82e8884400b0088025aac0bba22399c96f840d4791611dff8c0cd47ee51e9c0f
6490888f5a2bd08769c02c873600d2ec966d17641d24d34d6e627fe40db38286
c7855602ceade128de8c170fca98a81d5d9dcf8fb3e81fc2ed3ad5b88824fe24
e24f096e716c26e5f7d491fa5c5e6c4732bba43d296fdfc9f779f17df6fb3a24
85b879b36a3f102f47f84714a350d7e65da9e344d2047918f4ff9dfa853d6bb1
eb13d6014c1b99315b605bf5aa851a63c246d8dd05b4d2a0dc689af1a181429b
f4f850d66d46c312768f0d121f83fd194df15dd77b34b683e2680f9c60c4e10c
cfad7c24059ef06265ffd6f3e18fb473fe906b1256524436fa16ebd79117e597
f0ce685783f13707444c383b187990722b26789b17aa489e2216a118f23e8538
a5218b7d4787e7ce92104fd771e0425f6fb8f26fe04452a74354932a2246ad8f
9e7ce1b1d0d67ab87da6fb127dc29e724c7dc1652752ce88958e52c95923d1b9
88f61a3204606e6fb54e51ce273bf627bd5f761c4ad1b310a79a3725dab9410a
0d91dda1f05be4ae2acd21c57c88ec46558b76ce1df8c2727c878dceed935ac7
03830a6c94a485ac5bbfd5db07ef0eb1318fa2673cba7c9bac18035ff1bd77b0
ea8078c453b8aa0ad8fe299176258a9924fa9ec548e889ac1685308830b1b9f4
6134af94708b6232cf445f87ef7d39087004b42a12854f4607f97da5fc84d47c
eecb63f29c03d84457516ef900b06c64b8f7e59e72edef450107671e658a6632
63402673414d021b80f9d28e940a0243bf60935ea8d1fad31f810557eef8c5cd
e32d107f57755c3afa937aa5c08baff8589766819ac723125c7f8a2ca658fe84
2bae8eeea1a7be68240ab4d25c0217d86d3067414c6d68bc8916008aa7fbaf7d
b2f45c5e7b7230e8b9457690083d414895fc968c8b9fa25db7ab4bd7a9e58aee
5e7a91b598d3e802d7b7663dd4029ab263fa7936aa4a7f848eb4588bef7bf94b
3182ec447a354c533a8674d965be678a7f7b2320c786e74b195582792ef88dc5
82774f51a576b20edd780b3edca0d76b097c0ac224ed07253fe7412d3d367ba2
0ecf424c71ce967dff16fb719a5ef745910535809cab97496dd6b5465b7218c0
c8cf8361a68610fe24b052d3a576aa7851d701ce1d70ce97c67d8993904505c9
4918f6ae59b94a4c25e3d9d2fd2547f218ae6daa83a2c6f4bb9313e2d7560f09"

# Start the record of an installation that left none, with the files that are as it published them.
adopt_program() { # RECORD PROGRAM SERVICE START
  : >"$1.new" || return 1
  for adopted in "$2" "$3" "$4"; do
    [ -f "$adopted" ] && [ ! -L "$adopted" ] || continue
    adopted_line=$(record_line "$adopted" "$adopted") || return 1
    is_line_of "${adopted_line%% *}" "$older_program" || continue
    printf '%s\n' "$adopted_line" >>"$1.new" || return 1
  done
  mv -f -- "$1.new" "$1"
}

# End the record of what was removed. What stays is of the user, and an empty record says so: without one, the
# next removal would take it for an installation from before.
end_record() { # RECORD FILE...
  ended_record=$1
  shift
  for ended in "$@"; do
    if [ -e "$ended" ] || [ -L "$ended" ]; then
      : >"$ended_record"
      return
    fi
  done
  rm -f -- "$ended_record"
}
