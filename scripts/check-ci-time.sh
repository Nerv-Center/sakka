#!/bin/sh
# Fails a workflow that has run longer than its time budget. CI runs this as
# the last step of a workflow, with TIME_BUDGET_MINUTES in the step's
# environment. Woodpecker's agent sets CI_PIPELINE_STARTED to the time it
# started this workflow (Unix seconds), and CI_PIPELINE_NUMBER and
# CI_WORKFLOW_NAME. A script file rather than step commands, because
# Woodpecker substitutes ${...} in the workflow files.
set -eu

started=${CI_PIPELINE_STARTED-}
budget=${TIME_BUDGET_MINUTES-}
case $started in
  '' | *[!0-9]*)
    echo "CI_PIPELINE_STARTED is not a number of seconds: '$started'" >&2
    exit 2 ;;
esac
case $budget in
  '' | *[!0-9]*)
    echo "TIME_BUDGET_MINUTES is not a whole number of minutes: '$budget'" >&2
    exit 2 ;;
esac

elapsed=$(( $(date +%s) - started ))
echo "Pipeline ${CI_PIPELINE_NUMBER-unknown}, workflow ${CI_WORKFLOW_NAME-unknown}:" \
  "$(( elapsed / 60 )) min $(( elapsed % 60 )) s since the workflow started, budget $budget min."
if [ "$elapsed" -gt $(( budget * 60 )) ]; then
  echo "The workflow ran over its budget of $budget min." >&2
  exit 1
fi
