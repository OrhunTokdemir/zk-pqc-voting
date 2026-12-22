# shellcheck shell=bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Asking a person at the terminal to confirm by typing a word. Sourced by scripts/e2e.
#
# A terminal keeps the keys pressed while a script is still working and hands them to the next question, in front of
# the answer: one stray "l" made "sepolia" into "lsepolia" and cancelled a run. So early keys are thrown away first.
# That also means a word typed before its question was shown never counts as an answer to it.

# Throws away what was typed before now. Reading with -n takes the terminal out of its line mode, so a line without
# its Enter is seen as well; the short time limit ends the loop once nothing is left.
discard_typed() {
  while read -r -s -t 0.05 -n 1000 _; do :; done
}

# confirm_word WORD QUESTION: true only when the person types exactly WORD (spaces around it do not matter). After
# another answer it shows what it read and asks again, three times in all. Enter alone and the end of the input mean no.
confirm_word() {
  local word="$1" question="$2" answer="" try
  for try in 1 2 3; do
    discard_typed
    read -r -p "$question" answer || return 1
    [[ "$answer" == "$word" ]] && return 0
    [[ -n "$answer" ]] || return 1
    printf "That was %q, not exactly '%s'.\n" "$answer" "$word" >&2
    (( try == 3 )) || echo "Type only the word, or press Enter alone to cancel." >&2
  done
  return 1
}
