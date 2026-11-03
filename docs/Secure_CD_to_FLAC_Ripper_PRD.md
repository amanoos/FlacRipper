# Product Requirements Document (PRD)

## Secure CD-to-FLAC Ripper for Windows

### Discovery Utility and Full Application Roadmap

**Document status:** Draft --- discovery-first\
**Version:** 0.1\
**Date:** November 2, 2026\
**Target platform:** Windows 10/11, x64\
**Primary implementation language:** Rust\
**Desktop UI direction:** WebUI Desktop / WebView2 with TypeScript
frontend\
**Initial reference hardware:** HP HLDS DVDROM DUD1N, internal SATA

------------------------------------------------------------------------

## 1. Executive Summary

This project will deliver a Windows desktop application for creating
accurate, lossless FLAC archives from audio CDs. The intended product is
an audiophile-grade ripper with a deliberately simple user experience:
secure extraction and verification should be handled automatically using
a conservative, well-tested default profile rather than exposing a large
collection of specialist configuration options.

Development will begin with a separate **Optical Drive Capability
Discovery Utility**. This utility will identify the installed optical
drive, collect its firmware and device information, query supported
commands and capabilities where possible, run controlled tests, and
produce a machine-readable and human-readable capability report.

The discovery utility is a deliberate first milestone. Its results will
be used to validate assumptions about the user's HP HLDS DVDROM DUD1N
drive and to finalize the full ripper's requirements, drive
compatibility model, extraction strategy, and test plan.

The full application is strictly a CD audio ripping application.
Music-library management and audio playback are out of scope.

## 2. Product Vision and Goals

### 2.1 Vision

Build a reliable, transparent CD archival tool that turns an audio CD
into correctly tagged, lossless FLAC files while giving the user a clear
indication of extraction quality and verification status.

### 2.2 Primary goals

1.  Reliably identify and characterize Windows optical drives.
2.  Extract CD audio digitally without lossy conversion or audio
    processing.
3.  Use secure extraction techniques to detect and recover inconsistent
    reads.
4.  Correct for the drive's sample read offset when the offset is known
    and validated.
5.  Verify extracted tracks against independent reference databases when
    possible.
6.  Preserve useful disc structure and metadata, including an optional
    CUE sheet.
7.  Produce a detailed extraction log and reproducible results.
8.  Keep routine operation simple through sensible automatic defaults.
9.  Separate the ripping engine from the desktop UI so it can be tested
    independently.

### 2.3 Non-goals

-   Music library browsing or collection management.
-   Audio playback.
-   Streaming or media-server functionality.
-   CD burning or disc authoring.
-   DVD or Blu-ray data extraction.
-   General-purpose audio conversion.
-   A large expert settings panel exposing every drive-specific
    parameter.
-   Guaranteeing recovery of every damaged disc.
-   Claiming a rip is verified merely because FLAC encoding completed
    successfully.

## 3. Users and Primary Use Case

### Primary user

A technically capable Windows desktop user who wants to archive a
personal CD collection in lossless FLAC, values accurate extraction and
verifiable results, but does not want to manage numerous low-level
ripping options.

### Primary workflow

1.  Launch the application.
2.  Insert an audio CD.
3.  The application detects the disc and reads its table of contents.
4.  The application identifies the album and tracks using online
    metadata services.
5.  The user reviews or corrects metadata and selects tracks if desired.
6.  The user starts ripping using the default secure profile.
7.  The application extracts, retries questionable sectors, encodes
    FLAC, and performs available verification.
8.  The application saves FLAC tracks, optional CUE sheet, artwork, and
    extraction log.
9.  The application presents a clear final status for each track and the
    disc.

## 4. Known Environment and Initial Assumptions

### 4.1 Reference computer

-   HP Z4 G4 workstation.
-   Windows x64.
-   Internal SATA optical drive.

### 4.2 Reported optical drive

  -----------------------------------------------------------------------
  Attribute                           Reported value
  ----------------------------------- -----------------------------------
  Model string                        `hp HLDS DVDROM DUD1N`

  Connection                          Internal SATA (to be confirmed by
                                      utility)

  Reported firmware/version string    `10.0.26100.9711`

  Reported AccurateRip offset         +6 samples, based on a previously
                                      identified database entry with six
                                      submissions; must be independently
                                      rechecked and validated for this
                                      physical unit
  -----------------------------------------------------------------------

**Important uncertainty:** `10.0.26100.9711` may be the Windows driver
version rather than the optical drive's firmware revision. The discovery
utility must query the device's actual SCSI INQUIRY product revision and
separately report the Windows driver version.

The +6 sample offset is a preliminary research finding, not a confirmed
configuration value for the user's individual drive. The application
must not silently treat it as validated.

### 4.3 Hardware strategy

Use the existing internal SATA drive as the first reference device. Do
not require purchase of an external drive before characterization.

A second drive may be considered if tests show that the existing drive
has inadequate extraction behavior, poor damaged-disc recovery,
unsupported commands, or other material limitations. A USB drive is not
automatically superior to an internal SATA drive; bridge-chip
pass-through behavior and the drive mechanism both matter.

## 5. Delivery Strategy

The project is divided into two major deliverables.

### Deliverable A --- Optical Drive Capability Discovery Utility

A small standalone Windows utility that identifies the drive and
establishes an evidence-based capability profile.

### Deliverable B --- Secure CD-to-FLAC Ripper

The full desktop application, whose final requirements will be confirmed
after Deliverable A has generated test results and resolved technical
unknowns.

The discovery utility should be reusable by the final application or its
diagnostic subsystem where practical.

------------------------------------------------------------------------

# Part I --- Optical Drive Capability Discovery Utility

## 6. Utility Objectives

The utility must answer:

-   What exact optical drive is installed?
-   What vendor, product identifier, product revision, serial
    information (if exposed), and transport path does it report?
-   What Windows driver is associated with it?
-   Which relevant MMC commands are supported?
-   Can it read the CD table of contents and audio sectors?
-   What read offset is applicable, and how confident is that value?
-   Does it exhibit Accurate Stream behavior?
-   Does it cache audio reads?
-   Does it report C2 error information, and can that reporting be
    trusted?
-   Can it read relevant disc regions such as pregaps or
    lead-in/lead-out areas?
-   What limitations arise from the drive, Windows, or any USB/SATA
    bridge?
-   Which capabilities are confirmed, inferred, unsupported, or not yet
    tested?

The utility must distinguish between **capability advertised by a
drive**, **capability reported by a database**, and **behavior
demonstrated by a test**. These are not interchangeable.

## 7. Utility Functional Requirements

### 7.1 Drive discovery and identification

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  DU-001                  Enumerate available     Must
                          CD/DVD optical devices  
                          on Windows.             

  DU-002                  Display drive letter,   Must
                          device instance path,   
                          and                     
                          connection/transport    
                          information when        
                          available.              

  DU-003                  Query SCSI INQUIRY      Must
                          vendor, product         
                          identifier, and product 
                          revision through        
                          Windows SPTI where      
                          supported.              

  DU-004                  Retrieve Windows device Must
                          and driver details      
                          separately from device  
                          firmware information.   

  DU-005                  Display reported        Must
                          capabilities and the    
                          source of each result.  

  DU-006                  Handle multiple optical Should
                          drives and drive        
                          removal/ejection        
                          safely.                 

  DU-007                  Save a diagnostic       Must
                          report in JSON and      
                          readable HTML or        
                          Markdown.               
  -----------------------------------------------------------------------

### 7.2 MMC and device capability queries

The utility should use the SCSI Multimedia Commands (MMC) family and
Windows SCSI Pass Through Interface (SPTI) where appropriate.

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  DU-010                  Query the drive's       Must
                          supported feature       
                          descriptors using GET   
                          CONFIGURATION where     
                          supported.              

  DU-011                  Read the disc table of  Must
                          contents (TOC).         

  DU-012                  Query CD-Text           Should
                          availability and        
                          retrieve CD-Text when   
                          present.                

  DU-013                  Query relevant read     Must
                          capabilities and        
                          supported CDDA read     
                          command variants.       

  DU-014                  Record command          Must
                          failures, sense data,   
                          and unsupported-command 
                          responses.              

  DU-015                  Provide safe timeouts   Must
                          and cancellation for    
                          device commands.        

  DU-016                  Avoid issuing           Must
                          destructive or write    
                          commands. The utility   
                          is                      
                          diagnostic/read-only.   
  -----------------------------------------------------------------------

The implementation must validate command details against the applicable
MMC specifications and Windows SPTI documentation. It must not assume
every drive implements every optional command.

### 7.3 Read offset characterization

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  DU-020                  Look up a candidate     Must
                          read offset using the   
                          exact drive identity    
                          and an appropriate      
                          reference source, where 
                          available.              

  DU-021                  Display the candidate   Must
                          offset in samples and   
                          identify its source and 
                          confidence.             

  DU-022                  Support a controlled    Should
                          offset-validation       
                          procedure using         
                          suitable reference      
                          media or known data.    

  DU-023                  Distinguish             Must
                          database-derived offset 
                          from a measurement of   
                          the individual physical 
                          drive.                  

  DU-024                  Never automatically     Must
                          mark an offset as       
                          validated solely        
                          because a model-level   
                          database entry exists.  
  -----------------------------------------------------------------------

Offset sign conventions must be documented and tested. The application
must use one internal convention consistently and translate database
conventions explicitly.

### 7.4 Accurate Stream, caching, and C2 tests

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  DU-030                  Provide a test or       Should
                          documented assessment   
                          for Accurate Stream     
                          behavior.               

  DU-031                  Test for audio read     Should
                          caching using a         
                          repeatable procedure    
                          and report confidence.  

  DU-032                  Determine whether the   Must
                          drive advertises C2     
                          error-pointer support.  

  DU-033                  If practical, validate  Should
                          C2 reports against      
                          controlled repeat reads 
                          or known test media.    

  DU-034                  Mark C2 reliability as  Must
                          unknown unless          
                          sufficient evidence     
                          supports it.            

  DU-035                  Never rely exclusively  Must
                          on C2 pointers for      
                          secure extraction.      
  -----------------------------------------------------------------------

Some drive behaviors cannot be established reliably from a simple
capability query. The utility must be honest about the limits of its
tests and allow results to be marked **Unknown / Not tested**.

### 7.5 Extraction behavior tests

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  DU-040                  Read a disc TOC and     Must
                          identify audio/data     
                          tracks.                 

  DU-041                  Read a selected audio   Must
                          track to raw PCM        
                          without encoding or     
                          DSP.                    

  DU-042                  Perform repeat reads of Must
                          selected sectors and    
                          compare the PCM output. 

  DU-043                  Report read failures,   Must
                          retries, inconsistent   
                          sectors, and command    
                          sense information.      

  DU-044                  Test sector-boundary    Should
                          handling and            
                          overlapping reads.      

  DU-045                  Investigate HTOA and    Should
                          pregap access where     
                          supported.              

  DU-046                  Investigate             Could
                          lead-in/lead-out        
                          overread behavior       
                          without risking unsafe  
                          or misleading results.  

  DU-047                  Calculate checksums for Must
                          extracted PCM test      
                          data.                   
  -----------------------------------------------------------------------

The utility should use a clean, known-good audio CD for baseline tests.
A second disc with known scratches or read issues may be used for
recovery testing. Test outcomes must identify the media used because
disc condition affects results.

### 7.6 Report generation

Each report should include:

-   Utility version and test timestamp.
-   Windows version and architecture.
-   Drive letter and device instance path.
-   SCSI INQUIRY vendor, product, and revision.
-   Windows driver details, separately labeled.
-   Transport path and pass-through limitations.
-   MMC features and command results.
-   Candidate read offset, source, and confidence.
-   Accurate Stream, caching, and C2 findings.
-   TOC and audio-read test results.
-   Repeat-read consistency and checksum results.
-   Unsupported, failed, skipped, and untested items.
-   A concise compatibility assessment.
-   A JSON representation suitable for automated analysis and future
    drive-profile import.

## 8. Utility User Experience

The utility should remain intentionally small.

### Proposed screens

1.  **Drive Overview**
    -   Detected optical drives.
    -   Manufacturer/model/revision.
    -   Transport and Windows driver information.
    -   Overall test status.
2.  **Capability Tests**
    -   Run all safe tests.
    -   Run selected tests.
    -   Progress, cancellation, and diagnostic messages.
3.  **Extraction Test**
    -   Select an inserted audio CD.
    -   Read TOC.
    -   Select a track or test range.
    -   Perform repeated reads and compare results.
4.  **Results**
    -   Capability matrix.
    -   Confidence and evidence source.
    -   Warnings and unsupported features.
    -   Export JSON and human-readable report.

The utility should not require an internet connection for basic device
discovery and raw read tests. Online database lookups may be optional.

## 9. Utility Acceptance Criteria

The utility is acceptable for the first milestone when:

1.  It detects the HP HLDS DVDROM DUD1N on the target workstation.
2.  It reports actual device INQUIRY revision separately from the
    Windows driver version.
3.  It reads and displays the CD TOC for a standard audio CD.
4.  It extracts at least one audio track to raw PCM.
5.  It can repeat a read and compare the resulting PCM data.
6.  It reports read errors and relevant SCSI sense information.
7.  It reports offset information with source and confidence, without
    falsely labeling it as individually verified.
8.  It reports C2, caching, and Accurate Stream as confirmed, disproven,
    or unknown based on evidence.
9.  It exports a valid JSON report and a human-readable report.
10. It fails safely when a drive is absent, a disc is unreadable, a
    command is unsupported, or the user cancels a test.

------------------------------------------------------------------------

# Part II --- Full Secure CD-to-FLAC Ripper

## 10. Product Scope

The full application will be a Windows desktop CD audio ripper. It will
reuse the discovery utility's drive identification and capability
profile.

It will prioritize secure extraction, accurate metadata, lossless
output, verification, and a transparent audit log.

## 11. Full Application Functional Requirements

### 11.1 Disc detection and analysis

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  RIP-001                 Detect insertion and    Must
                          removal of audio CDs.   

  RIP-002                 Read disc TOC and       Must
                          identify audio and data 
                          tracks.                 

  RIP-003                 Display disc and track  Must
                          duration, number, and   
                          type.                   

  RIP-004                 Detect CD-Text when     Should
                          available.              

  RIP-005                 Identify pregaps and    Should
                          support HTOA where the  
                          drive permits.          

  RIP-006                 Support mixed-mode      Must
                          discs by clearly        
                          identifying non-audio   
                          tracks and excluding    
                          them from audio         
                          ripping.                
  -----------------------------------------------------------------------

### 11.2 Metadata and artwork

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  RIP-010                 Query MusicBrainz using Must
                          disc identifiers        
                          derived from the TOC.   

  RIP-011                 Present candidate       Must
                          releases when multiple  
                          matches exist.          

  RIP-012                 Allow manual correction Must
                          of album and track      
                          metadata.               

  RIP-013                 Retrieve artwork from   Should
                          the Cover Art Archive   
                          when available.         

  RIP-014                 Embed artwork in FLAC   Should
                          files.                  

  RIP-015                 Respect MusicBrainz and Must
                          Cover Art Archive usage 
                          policies, rate limits,  
                          and attribution         
                          requirements.           

  RIP-016                 Work without online     Must
                          metadata services using 
                          CD-Text or manual       
                          entry.                  
  -----------------------------------------------------------------------

Metadata fields should include album title, album artist, track artist,
track title, track number, disc number, date/year, genre, and relevant
MusicBrainz identifiers where available.

### 11.3 Secure extraction engine

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  RIP-020                 Extract CDDA as         Must
                          original 16-bit, 44.1   
                          kHz, stereo PCM.        

  RIP-021                 Use drive-specific read Must
                          offset correction when  
                          known and validated.    

  RIP-022                 Use secure extraction   Must
                          with overlapping reads  
                          and consistency checks. 

  RIP-023                 Detect inconsistent     Must
                          reads and automatically 
                          retry questionable      
                          regions.                

  RIP-024                 Account for drive audio Must
                          caching when designing  
                          repeat-read             
                          verification.           

  RIP-025                 Use C2 information only Must
                          when the drive profile  
                          establishes adequate    
                          reliability; never make 
                          it the sole basis of    
                          secure extraction.      

  RIP-026                 Record unrecoverable or Must
                          persistently            
                          inconsistent sectors.   

  RIP-027                 Support a configurable  Must
                          internal retry policy,  
                          with a simple           
                          user-facing default.    

  RIP-028                 Handle track            Must
                          boundaries, pregaps,    
                          and disc boundaries     
                          correctly.              

  RIP-029                 Preserve unmodified PCM Must
                          audio; no               
                          normalization,          
                          resampling, EQ, or      
                          other DSP.              

  RIP-030                 Identify pre-emphasis   Should
                          where reliable          
                          detection is possible   
                          and document the        
                          result. Do not silently 
                          apply de-emphasis to    
                          archival PCM.           
  -----------------------------------------------------------------------

The extraction engine must be conservative. It must not claim that
repeated identical reads prove correctness if the drive is returning
cached data or if its error reporting is unreliable.

### 11.4 FLAC encoding and output

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  RIP-040                 Encode extracted PCM to Must
                          FLAC without lossy      
                          processing.             

  RIP-041                 Use a default           Must
                          compression level of 8, 
                          with no claim that      
                          higher compression      
                          improves audio quality. 

  RIP-042                 Write standard Vorbis   Must
                          comments and embedded   
                          artwork where           
                          available.              

  RIP-043                 Verify FLAC stream      Must
                          integrity after         
                          encoding.               

  RIP-044                 Support one FLAC file   Must
                          per audio track.        

  RIP-045                 Optionally generate a   Should
                          CUE sheet preserving    
                          disc track layout.      

  RIP-046                 Use a predictable       Must
                          folder and filename     
                          template.               

  RIP-047                 Avoid overwriting       Must
                          existing files without  
                          explicit user           
                          confirmation.           

  RIP-048                 Write output safely     Must
                          using temporary files   
                          and atomic rename where 
                          practical.              
  -----------------------------------------------------------------------

Suggested default output structure:

``` text
Music/
  Artist/
    Year - Album/
      01 - Track Title.flac
      02 - Track Title.flac
      cover.jpg
      Album.cue
      rip.log
```

### 11.5 Verification and reporting

  -----------------------------------------------------------------------
  ID                      Requirement             Priority
  ----------------------- ----------------------- -----------------------
  RIP-050                 Calculate track         Must
                          checksums and retain    
                          the relevant checksum   
                          type and scope.         

  RIP-051                 Query AccurateRip when  Must
                          a valid disc identity   
                          and service response    
                          are available.          

  RIP-052                 Integrate CTDB          Should
                          verification and        
                          correction only after   
                          its protocol,           
                          licensing, and          
                          implementation          
                          feasibility are         
                          established.            

  RIP-053                 Clearly distinguish     Must
                          database verification,  
                          local read consistency, 
                          FLAC integrity, and     
                          successful encoding.    

  RIP-054                 Produce a detailed      Must
                          per-disc and per-track  
                          extraction log.         

  RIP-055                 Preserve enough         Must
                          information to          
                          reproduce or audit a    
                          rip.                    

  RIP-056                 Never label a track     Must
                          "Verified" solely       
                          because FLAC decoding   
                          succeeds.               
  -----------------------------------------------------------------------

### 11.6 User-facing result states

The application should use simple, clearly defined states:

-   **Accurately Verified** --- A matching independent reference result
    was obtained for the applicable track/disc identity.
-   **Securely Extracted --- Not Database Verified** --- Local secure
    extraction completed without unresolved read inconsistencies, but no
    independent database match was available.
-   **Recovered --- Unverified** --- Retries or recovery procedures
    produced an output, but the result could not be independently
    confirmed or some uncertainty remains.
-   **Needs Attention** --- Persistent inconsistencies, read failures,
    or other issues require user review.
-   **Failed** --- Extraction did not produce a usable output.

The application must explain that lack of an AccurateRip match does not
automatically mean a rip is defective. Different pressings, offsets, or
database coverage can affect matching.

## 12. Simplified Default Configuration

The application should ship with a conservative default profile.

  -----------------------------------------------------------------------
  Option                              Default behavior
  ----------------------------------- -----------------------------------
  Extraction mode                     Secure

  PCM source format                   CD original: 16-bit / 44.1 kHz /
                                      stereo

  FLAC compression                    Level 8

  Drive offset                        Use validated drive profile;
                                      otherwise report unknown

  Read retries                        Automatic, bounded retry policy

  Overlapping reads                   Enabled where supported by the
                                      extraction strategy

  Audio cache handling                Based on characterized drive
                                      behavior

  C2 pointers                         Disabled unless validated for the
                                      drive

  AccurateRip                         Enabled when available

  CTDB                                Planned; enable after integration
                                      validation

  Artwork                             Retrieve automatically when
                                      available

  CUE sheet                           Generate by default or offer a
                                      simple preference

  Extraction log                      Always enabled

  DSP / normalization                 Never

  Output format                       One FLAC per audio track
  -----------------------------------------------------------------------

Advanced diagnostics may be available in a separate diagnostic view, but
ordinary users should not need to configure low-level extraction
parameters.

## 13. Proposed Technical Architecture

### 13.1 Architectural principles

-   Rust owns all device access, extraction, encoding orchestration,
    metadata services, persistence, and job management.
-   The frontend is a presentation layer and must not contain ripping
    logic.
-   The ripping engine must be independently testable without the
    desktop UI.
-   Hardware-specific behavior must be isolated behind a drive
    abstraction and capability profile.
-   Long-running work must not block the UI.
-   All device commands must have bounded timeouts, cancellation
    behavior, and structured error reporting.

### 13.2 Proposed stack

  -----------------------------------------------------------------------
  Layer                   Technology              Responsibility
  ----------------------- ----------------------- -----------------------
  Language                Stable Rust             Core implementation

  Desktop host            Microsoft WebUI         Native Windows host and
                          Desktop, subject to     web UI integration
                          prototype validation    

  Web rendering           WebView2                Frontend rendering

  Frontend                TypeScript, HTML, Web   Desktop UI
                          Components              

  Styling                 Tailwind CSS            Visual design

  Windows device access   Windows SPTI and        Optical-drive
                          relevant Windows APIs   communication

  Drive command set       SCSI MMC                TOC, inquiry, CDDA
                                                  reads, feature queries

  Async runtime           Tokio                   Background work

  Serialization           Serde                   Data models and JSON
                                                  reports

  HTTP client             Reqwest                 MusicBrainz and artwork
                                                  services

  FLAC                    libFLAC through a       Lossless encoding and
                          maintained Rust binding validation
                          or FFI layer            

  Metadata                Lofty, subject to       FLAC tagging
                          Vorbis-comment and      
                          artwork compatibility   
                          tests                   

  Database                SQLite with SQLx        Settings, history,
                                                  drive profiles

  Logging                 tracing and             Diagnostics and
                          tracing-subscriber      extraction logs

  Build                   Cargo and npm           Backend and frontend
                                                  builds
  -----------------------------------------------------------------------

**Framework validation gate:** Confirm the exact WebUI Desktop SDK,
current Windows support, API maturity, licensing, packaging
requirements, and IPC model before committing to it. Do not assume that
all WebUI projects or similarly named frameworks provide the same
capabilities. If the selected framework cannot meet deployment or IPC
requirements, evaluate a Rust host with WebView2 directly.

### 13.3 Suggested Rust module structure

``` text
cd-flac-ripper/
├── Cargo.toml
├── package.json
├── frontend/
│   ├── index.html
│   └── src/
│       ├── app.ts
│       ├── components/
│       └── styles/
├── crates/
│   ├── drive-discovery/
│   ├── mmc-transport/
│   ├── cd-extraction/
│   ├── secure-rip/
│   ├── flac-encoding/
│   ├── metadata/
│   ├── verification/
│   └── app-core/
├── desktop/
│   └── src/
│       └── main.rs
├── tests/
│   ├── fixtures/
│   ├── drive-tests/
│   └── audio-tests/
└── docs/
    ├── drive-capability-report-schema.md
    └── extraction-log-schema.md
```

The discovery utility should initially be a separate executable that
reuses `drive-discovery` and `mmc-transport`. The final application can
reuse those crates without embedding the utility's UI.

## 14. Non-Functional Requirements

### Reliability and data integrity

-   Never silently discard extraction errors.
-   Never silently overwrite existing output.
-   Validate output FLAC files after encoding.
-   Use safe temporary-file handling and recoverable job state.
-   Persist logs even when a rip fails or is cancelled.
-   Make drive-specific assumptions explicit and traceable to evidence.

### Performance

-   Keep the UI responsive during all operations.
-   Use asynchronous jobs and progress events.
-   Avoid unnecessary disk writes and repeated encoding.
-   Do not optimize for maximum ripping speed at the expense of
    extraction confidence.

### Security

-   No administrator privileges should be required for ordinary
    operation if Windows device access permits it.
-   Do not execute downloaded metadata or artwork content.
-   Validate external data and file paths.
-   Use least-privilege access.
-   Keep network metadata access separate from the local extraction
    path.

### Compatibility

-   Initial target: Windows 10/11 x64, subject to framework and SDK
    support validation.
-   Initial hardware validation: HP Z4 G4 with HLDS DVDROM DUD1N.
-   Design for other SATA and USB optical drives.
-   Detect and report limitations caused by USB bridge devices or
    Windows pass-through restrictions.

### Maintainability and testability

-   Unit-test parsing, offset calculations, checksums, metadata mapping,
    and file naming.
-   Test the extraction engine against captured or synthetic sector
    fixtures where possible.
-   Keep hardware integration tests separate from ordinary CI.
-   Version the drive-profile and diagnostic-report schemas.
-   Record the exact tool and library versions used in test reports.

## 15. Risks and Technical Unknowns

  -----------------------------------------------------------------------
  Risk / unknown          Impact                  Mitigation / discovery
                                                  action
  ----------------------- ----------------------- -----------------------
  DUD1N secure extraction High                    Run drive
  behavior unknown                                characterization and
                                                  repeat-read tests

  Reported firmware value Medium                  Query SCSI INQUIRY
  may be Windows driver                           revision and Windows
  version                                         driver separately

  +6 sample offset may    High                    Confirm source,
  not be validated for                            convention, and test
  this physical unit                              result

  C2 reporting may be     High                    Treat as unknown until
  unreliable                                      validated; do not rely
                                                  on C2 alone

  Audio caching may       High                    Characterize cache
  compromise repeat-read                          behavior and implement
  tests                                           cache-aware reads

  Windows SPTI behavior   High                    Build a focused SPTI
  may vary by device and                          prototype and capture
  OS                                              sense data

  USB bridges may block   Medium                  Test representative USB
  MMC pass-through                                devices before claiming
                                                  broad compatibility

  AccurateRip / CTDB      Medium                  Review current
  integration details and                         protocols, policies,
  terms                                           licensing, and service
                                                  limits

  WebUI Desktop SDK       Medium                  Validate framework with
  maturity or packaging                           a minimal Windows
  limitations                                     prototype

  Used optical drives may Medium                  Test individual
  be worn or inconsistent                         physical units rather
                                                  than relying only on
                                                  model reputation
  -----------------------------------------------------------------------

## 16. Development Milestones and Exit Gates

### Milestone 0 --- Technical and dependency validation

-   Confirm WebUI Desktop framework identity, SDK, licensing, and
    Windows deployment model.
-   Confirm the Rust SPTI approach and required Windows permissions.
-   Review MMC command references.
-   Select candidate FLAC encoding integration.
-   Review metadata and verification service terms.

**Exit gate:** A minimal Rust program can identify the optical drive and
issue a safe SPTI inquiry command.

### Milestone 1 --- Optical Drive Discovery Utility

-   Enumerate optical drives.
-   Read SCSI INQUIRY and device revision.
-   Query relevant MMC features.
-   Read TOC.
-   Perform raw audio reads.
-   Compare repeated reads.
-   Generate diagnostic JSON and human-readable report.

**Exit gate:** The utility produces a complete, honest capability report
for the HP DUD1N, including unknowns.

### Milestone 2 --- Extraction proof of concept

-   Read a selected audio track to raw PCM.
-   Implement sample offset handling behind a testable abstraction.
-   Test sector overlap and boundary behavior.
-   Compare repeated reads.
-   Validate PCM output against known references where possible.

**Exit gate:** Repeatable PCM extraction from the reference drive with
documented limitations.

### Milestone 3 --- FLAC and local validation

-   Encode PCM into FLAC.
-   Add basic Vorbis comments.
-   Validate FLAC decoding and checksums.
-   Generate a basic extraction log.

**Exit gate:** A complete CD track can be extracted and saved as a valid
lossless FLAC file.

### Milestone 4 --- Secure extraction

-   Implement cache-aware read strategy.
-   Implement retries and inconsistent-sector tracking.
-   Add drive profiles.
-   Validate C2 handling policy.
-   Add clear extraction status classification.

**Exit gate:** Secure extraction behavior is tested with clean and
imperfect discs, and uncertainty is reported honestly.

### Milestone 5 --- Metadata and independent verification

-   Integrate MusicBrainz.
-   Integrate Cover Art Archive.
-   Integrate AccurateRip.
-   Evaluate and integrate CTDB.
-   Add CUE generation and final tagging.

**Exit gate:** A disc can be identified, ripped, tagged, verified where
possible, and audited.

### Milestone 6 --- Desktop UI and packaging

-   Implement the WebUI Desktop interface.
-   Add drive/disc status, track selection, metadata review, progress,
    and results.
-   Add settings limited to meaningful user choices.
-   Package and test on clean Windows systems.

**Exit gate:** A user can complete the full workflow without
command-line interaction.

## 17. Decisions to Finalize After the Discovery Utility

The following requirements must remain provisional until the discovery
report and prototypes are available:

1.  Whether the DUD1N is suitable as the primary supported drive.
2.  The validated read offset and its sign convention.
3.  Whether the drive exhibits Accurate Stream behavior.
4.  Whether audio caching is present and how it should be defeated.
5.  Whether C2 information is available and trustworthy.
6.  Which MMC commands and read modes work through Windows SPTI.
7.  Whether HTOA and boundary overreading can be supported.
8.  The practical retry and overlap strategy for this drive.
9.  Whether a second, known-compatible drive should be recommended.
10. Whether WebUI Desktop is the final desktop host or a direct WebView2
    host is preferable.

## 18. Definition of Done --- Full Product

The full product is ready for an initial release when:

-   The reference drive and at least one additional supported drive have
    documented capability profiles, or the product clearly limits its
    compatibility claims to tested hardware.
-   Standard audio CDs can be ripped to individual FLAC tracks.
-   The PCM source is preserved without lossy processing or DSP.
-   Secure extraction, retry behavior, and unresolved errors are
    documented.
-   Drive offset handling is correct for validated profiles.
-   FLAC files pass integrity validation.
-   Metadata and artwork can be retrieved or entered manually.
-   AccurateRip verification is performed when supported and available.
-   Verification states are accurate and not overstated.
-   Extraction logs and optional CUE sheets are generated.
-   The application handles cancellation, drive removal, unreadable
    discs, and existing output safely.
-   The application remains responsive and can be installed and run on
    the supported Windows environment.

## 19. References and Research Starting Points

These are starting points for technical validation; verify current
documentation, versions, and terms during implementation.

-   Microsoft WebUI Desktop: https://github.com/webui-dev/webui
-   Microsoft WebView2:
    https://learn.microsoft.com/microsoft-edge/webview2/
-   Windows SCSI Pass Through Interface:
    https://learn.microsoft.com/windows-hardware/drivers/storage/scsi-pass-through
-   SCSI Multimedia Commands (MMC): consult the applicable T10 standards
    and command references.
-   Exact Audio Copy: https://www.exactaudiocopy.de/
-   AccurateRip: https://www.accuraterip.com/
-   AccurateRip drive offsets:
    https://www.accuraterip.com/driveoffsets.htm
-   CUETools / CTDB: https://cue.tools/
-   MusicBrainz API: https://musicbrainz.org/doc/MusicBrainz_API
-   Cover Art Archive: https://coverartarchive.org/
-   FLAC: https://xiph.org/flac/
-   Lofty Rust crate: https://crates.io/crates/lofty
-   Tokio: https://tokio.rs/
-   SQLx: https://github.com/launchbadge/sqlx

------------------------------------------------------------------------

## Appendix A --- Initial Drive Profile Example

This is an illustrative profile, not a validated result for the physical
DUD1N drive.

``` json
{
  "vendor": "HL-DT-ST",
  "product": "DVDROM DUD1N",
  "reported_name": "hp HLDS DVDROM DUD1N",
  "device_revision": null,
  "windows_driver_version": "10.0.26100.9711",
  "transport": "SATA",
  "read_offset_samples": {
    "value": 6,
    "source": "Preliminary AccurateRip model-level lookup",
    "submissions": 6,
    "validated_for_physical_drive": false
  },
  "accurate_stream": "unknown",
  "audio_cache": "unknown",
  "c2_reporting": "unknown",
  "htoa": "unknown",
  "lead_in_overread": "unknown",
  "lead_out_overread": "unknown"
}
```

## Appendix B --- Core Product Principle

**Make the safe, technically sound choice the default. Make uncertainty
visible. Never claim more certainty than the extraction evidence
supports.**
