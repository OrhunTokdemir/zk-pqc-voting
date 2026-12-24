# shellcheck shell=bash
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Asking a person to confirm by typing a word: at the terminal, or on the page of `make demo`. Sourced by scripts/e2e.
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

# The seconds a question on the demo's page waits for its answer (docs/decisions.md, "Sahte oylama sayfasında deneme
# ağları"). No answer is a no.
PAGE_WAIT=600
page_questions=0

# confirm_page KIND WORD JSON: the same question on the page of `make demo` (scripts/demo/run.mjs), which holds this
# script's input and output. Prints `e2e: question N KIND WORD SECONDS JSON` and is true only when the line `N WORD`
# comes within PAGE_WAIT seconds. JSON holds what the page shows: amounts, never a secret. Every question has its own
# number, so an answer to an earlier one never counts for this one; the page's server passes on an answer only while its
# question is open.
confirm_page() {
  local kind="$1" word="$2" json="$3" line="" result=timeout end got
  page_questions=$((page_questions + 1))
  echo "e2e: question $page_questions $kind $word $PAGE_WAIT $json"
  end=$((SECONDS + PAGE_WAIT))
  while (( SECONDS < end )); do
    got=0
    read -r -t "$((end - SECONDS))" line || got=$?
    if (( got > 128 )); then break; fi # the time is over
    if (( got )); then result=closed; break; fi # the page is gone: its end of the pipe is closed
    case "$line" in
      "$page_questions $word") result=yes; break ;;
      "$page_questions no") result=no; break ;;
    esac
  done
  echo "e2e: answer $page_questions $result"
  [[ "$result" == yes ]]
}
