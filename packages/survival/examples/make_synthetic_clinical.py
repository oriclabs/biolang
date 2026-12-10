"""Synthetic clinical cohort for cancer_survival.bl.

Writes data/clinical.csv (patient_id, os_months, os_event, stage, age,
treatment). The patients are invented. Survival times are drawn from an
exponential model with known hazard ratios, so the Kaplan-Meier, log-rank
and Cox steps of the example have something real to find:

    stage      HR 1.7 per step (I -> IV)
    age        HR 1.2 per 10 years
    immuno     HR 0.70 vs chemo
    combo      HR 0.50 vs chemo

Censoring is a mix of random loss to follow-up and an administrative cutoff
at 60 months. Run from any folder; the output goes next to this script.
"""
import math
import os
import random

random.seed(20241)

N = 160
BASE_HAZARD = 0.012  # per month, for a stage I, 60-year-old on chemo
STAGE_LOG_HR = math.log(1.7)
AGE_LOG_HR_PER10 = math.log(1.2)
TREAT_LOG_HR = {"chemo": 0.0, "immuno": math.log(0.70), "combo": math.log(0.50)}
ADMIN_CUTOFF = 60.0

out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
os.makedirs(out_dir, exist_ok=True)

stages = ["I", "II", "III", "IV"]
stage_weights = [0.22, 0.30, 0.28, 0.20]
treatments = ["chemo", "immuno", "combo"]

rows = []
for i in range(N):
    stage_idx = random.choices(range(4), weights=stage_weights)[0]
    age = round(min(88.0, max(32.0, random.gauss(62.0, 10.0))))
    treatment = treatments[i % 3]
    lp = (stage_idx * STAGE_LOG_HR
          + (age - 60) / 10.0 * AGE_LOG_HR_PER10
          + TREAT_LOG_HR[treatment])
    hazard = BASE_HAZARD * math.exp(lp)
    event_time = random.expovariate(hazard)
    loss_time = random.expovariate(1.0 / 120.0)
    follow_up = min(loss_time, ADMIN_CUTOFF)
    if event_time <= follow_up:
        os_months, event = event_time, 1
    else:
        os_months, event = follow_up, 0
    os_months = max(0.5, round(os_months, 1))
    rows.append((f"PT{i + 1:04d}", os_months, event, stages[stage_idx], age, treatment))

path = os.path.join(out_dir, "clinical.csv")
with open(path, "w", newline="\n") as f:
    f.write("patient_id,os_months,os_event,stage,age,treatment\n")
    for r in rows:
        f.write(",".join(str(x) for x in r) + "\n")

print(f"{len(rows)} patients, {sum(r[2] for r in rows)} events -> {path}")
