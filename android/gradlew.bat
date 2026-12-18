@rem Gradle wrapper launcher for the Lumina Player Android shell (Windows).
@rem
@rem The binary gradle\wrapper\gradle-wrapper.jar is intentionally not
@rem fabricated here. Bootstrap it once with Gradle 8.13+ and JDK 17:
@rem   cd android && gradle wrapper --gradle-version 8.13 --distribution-type bin
@echo off
setlocal

set "APP_HOME=%~dp0"
set "WRAPPER_JAR=%APP_HOME%gradle\wrapper\gradle-wrapper.jar"

if not exist "%WRAPPER_JAR%" (
    echo error: missing %WRAPPER_JAR% 1>&2
    echo Bootstrap it once with Gradle 8.13+ installed by running: gradle wrapper --gradle-version 8.13 --distribution-type bin 1>&2
    exit /b 1
)

if defined JAVA_HOME (
    set "JAVA_EXE=%JAVA_HOME%\bin\java.exe"
) else (
    set "JAVA_EXE=java"
)

"%JAVA_EXE%" %JAVA_OPTS% %GRADLE_OPTS% -Dorg.gradle.appname=gradlew -classpath "%WRAPPER_JAR%" org.gradle.wrapper.GradleWrapperMain %*
