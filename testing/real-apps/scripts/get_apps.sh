#!/usr/bin/env bash
# Downloads the three approved test applications from their official sources, verifies the
# published checksums, and builds PetClinic. Everything lands in testing/real-apps/downloads
# (gitignored). Re-running skips what is already present and verified.
set -euo pipefail
DL="$(cd "$(dirname "$0")/.." && pwd)/downloads"
TOMCAT_V=10.1.61
H2_V=2.5.252
mkdir -p "$DL/tomcat" "$DL/h2" "$DL/petclinic"

# Apache Tomcat (official binary zip + .sha512 from dlcdn.apache.org; archive.apache.org keeps old versions)
cd "$DL/tomcat"
Z=apache-tomcat-$TOMCAT_V-windows-x64.zip
B=https://dlcdn.apache.org/tomcat/tomcat-10/v$TOMCAT_V/bin
[ -f "$Z" ] || curl -sfLO "$B/$Z" || curl -sfLO "https://archive.apache.org/dist/tomcat/tomcat-10/v$TOMCAT_V/bin/$Z"
[ -f "$Z.sha512" ] || curl -sfLO "$B/$Z.sha512" || curl -sfLO "https://archive.apache.org/dist/tomcat/tomcat-10/v$TOMCAT_V/bin/$Z.sha512"
[ "$(cut -d' ' -f1 "$Z.sha512")" = "$(sha512sum "$Z" | cut -d' ' -f1)" ] || { echo "Tomcat SHA-512 MISMATCH"; exit 1; }
echo "Tomcat $TOMCAT_V SHA-512 verified"
[ -d apache-tomcat-$TOMCAT_V ] || unzip -q "$Z"

# H2 (Maven Central jar + .sha1)
cd "$DL/h2"
J=h2-$H2_V.jar
M=https://repo1.maven.org/maven2/com/h2database/h2/$H2_V
[ -f "$J" ] || curl -sfLO "$M/$J"
[ -f "$J.sha1" ] || curl -sfLO "$M/$J.sha1"
[ "$(cut -c1-40 "$J.sha1")" = "$(sha1sum "$J" | cut -d' ' -f1)" ] || { echo "H2 SHA-1 MISMATCH"; exit 1; }
echo "H2 $H2_V SHA-1 verified"

# Spring PetClinic (official GitHub repo; the Maven wrapper fetches its declared deps from Maven Central)
cd "$DL/petclinic"
[ -d src ] || git clone --depth 1 https://github.com/spring-projects/spring-petclinic.git src
cd src
git log -1 --format='PetClinic commit %H (%cd)'
ls target/spring-petclinic-*.jar >/dev/null 2>&1 || MAVEN_OPTS="-Xmx384m -XX:+UseSerialGC" ./mvnw -q -B -DskipTests \
  -Dcheckstyle.skip -Dspring-javaformat.skip=true -Djacoco.skip=true package
ls target/spring-petclinic-*.jar
